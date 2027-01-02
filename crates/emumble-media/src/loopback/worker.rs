//! Loopback worker thread, zero-alloc frame emitter, silence padding, and HAL rebind.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use emumble_core::{lock_unpoisoned, sanitize_clamped};
use tokio::sync::{Notify, mpsc};
use tracing::{debug, warn};

use super::resampler::LoopbackResampler;
use super::{LoopbackRingProducer, SharedLoopbackState};
use crate::hal::{ActiveLoopbackSession, LoopbackHal, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::session::TokioWorkerThread;
use crate::traits::{LOOPBACK_CHANNELS, LoopbackAudioConfig};

const MAX_SILENCE_CATCHUP_FRAMES: usize = 3;
const REBIND_BACKOFF_MS: u64 = 100;

pub(super) struct LoopbackWorkerArgs {
    pub(super) hal: Arc<dyn LoopbackHal>,
    pub(super) shared: Arc<SharedLoopbackState>,
    pub(super) initial_session: Box<dyn ActiveLoopbackSession>,
    pub(super) initial_config: LoopbackAudioConfig,
    pub(super) raw_rx: mpsc::Receiver<RawLoopbackChunk>,
    pub(super) event_rx: mpsc::Receiver<LoopbackSessionEvent>,
    pub(super) ring_producer: LoopbackRingProducer,
    pub(super) resampler: LoopbackResampler,
}

/// Separate from [`LoopbackResampler`] so resampled slices stream directly into the ring/sink
/// with zero heap allocations per chunk.
struct LoopbackEmitter {
    shared: Arc<SharedLoopbackState>,
    ring_producer: LoopbackRingProducer,
    frame_duration_ms: u32,
    next_pts_us: u64,
    gain_scratch: Vec<f32>,
}

impl LoopbackEmitter {
    fn publish_scratch(&mut self, is_silence: bool) {
        let pts_us = self.next_pts_us;
        self.next_pts_us = self
            .next_pts_us
            .saturating_add(u64::from(self.frame_duration_ms) * 1_000);
        let _ = self.ring_producer.push_interleaved(&self.gain_scratch);

        {
            let mut status = lock_unpoisoned(&self.shared.status);
            if is_silence {
                status.silence_frames_emitted = status.silence_frames_emitted.saturating_add(1);
            } else {
                status.captured_frames = status.captured_frames.saturating_add(1);
            }
        }
        let sink = lock_unpoisoned(&self.shared.sink).clone();
        if let Some(sink) = sink {
            sink.on_loopback_pcm(&self.gain_scratch, pts_us, is_silence);
        }
    }

    fn emit_48khz_frame(
        &mut self,
        samples_48k_stereo: &[f32],
        out_samples: usize,
        is_silence: bool,
    ) {
        if self.gain_scratch.len() != out_samples {
            self.gain_scratch.resize(out_samples, 0.0);
        }
        apply_gain_and_mute(
            samples_48k_stereo,
            &mut self.gain_scratch,
            is_silence || self.shared.muted.load(Ordering::Acquire),
            f32::from_bits(self.shared.gain_bits.load(Ordering::Acquire)),
        );
        self.publish_scratch(is_silence);
    }

    fn emit_silence_frame(&mut self, out_samples: usize) {
        if self.gain_scratch.len() != out_samples {
            self.gain_scratch.resize(out_samples, 0.0);
        }
        self.gain_scratch.fill(0.0);
        self.publish_scratch(true);
    }
}

struct WorkerCtx {
    hal: Arc<dyn LoopbackHal>,
    session: Option<Box<dyn ActiveLoopbackSession>>,
    config: LoopbackAudioConfig,
    raw_rx: mpsc::Receiver<RawLoopbackChunk>,
    event_rx: mpsc::Receiver<LoopbackSessionEvent>,
    resampler: LoopbackResampler,
    emitter: LoopbackEmitter,
    follow_default: bool,
}

impl WorkerCtx {
    fn frame_duration(&self) -> Duration {
        Duration::from_millis(u64::from(self.config.frame_duration_ms))
    }

    fn out_samples(&self) -> usize {
        self.resampler.out_frames_per_packet() * usize::from(LOOPBACK_CHANNELS)
    }

    fn rebuild_resampler(&mut self, rate_hz: u32, channels: u16, frame_ms: u32) {
        match self.resampler.reconfigure(rate_hz, channels, frame_ms) {
            Ok(true) => {
                self.emitter.frame_duration_ms = frame_ms;
                self.emitter
                    .shared
                    .native_rate_hz
                    .store(rate_hz, Ordering::Release);
                self.emitter
                    .shared
                    .native_channels
                    .store(u32::from(channels), Ordering::Release);
                self.emitter
                    .shared
                    .resampler_rebuilds
                    .fetch_add(1, Ordering::AcqRel);
                debug!(
                    rate_hz,
                    channels, frame_ms, "rebuilt loopback resampler dynamically"
                );
            }
            Ok(false) => {}
            Err(err) => {
                warn!(
                    rate_hz,
                    channels, "failed to rebuild loopback resampler: {err}"
                );
            }
        }
    }

    fn handle_chunk(&mut self, chunk: RawLoopbackChunk) -> bool {
        if chunk.samples_interleaved.is_empty() {
            return false;
        }
        self.rebuild_resampler(
            chunk.sample_rate_hz,
            chunk.channels,
            self.config.frame_duration_ms,
        );
        let out_samples = self.out_samples();
        let is_silent = chunk.is_silent;
        let mut emitted_any = false;
        let emitter = &mut self.emitter;
        if let Err(err) = self
            .resampler
            .push_interleaved(&chunk.samples_interleaved, |frame| {
                emitted_any = true;
                emitter.emit_48khz_frame(frame, out_samples, is_silent);
            })
        {
            warn!("failed processing loopback chunk: {err}");
            return false;
        }
        emitted_any
    }

    fn handle_event(&mut self, event: LoopbackSessionEvent) {
        match event {
            LoopbackSessionEvent::DefaultDeviceChanged {
                device_id,
                sample_rate_hz,
                channels,
            } => {
                if self.follow_default {
                    lock_unpoisoned(&self.emitter.shared.status).device_id = Some(device_id);
                }
                self.rebuild_resampler(sample_rate_hz, channels, self.config.frame_duration_ms);
            }
            LoopbackSessionEvent::FormatChanged {
                sample_rate_hz,
                channels,
            } => self.rebuild_resampler(sample_rate_hz, channels, self.config.frame_duration_ms),
            LoopbackSessionEvent::DeviceInvalidated { reason } => {
                warn!(%reason, "loopback device invalidated; attempting rebind");
                self.session = None;
            }
            LoopbackSessionEvent::Error { reason } => warn!(%reason, "loopback HAL session error"),
        }
    }

    fn rebind_session(&mut self) -> bool {
        self.session = None;
        let (raw_tx, raw_rx) = mpsc::channel(64);
        let (event_tx, event_rx) = mpsc::channel(16);
        let mut rebind_cfg = self.config.clone();
        if self.follow_default {
            rebind_cfg.device_id = None;
        }
        match self.hal.start_session(&rebind_cfg, raw_tx, event_tx) {
            Ok(session) => {
                let rate = session.sample_rate_hz();
                let ch = session.channels();
                let id = session.device_id().to_owned();
                self.raw_rx = raw_rx;
                self.event_rx = event_rx;
                self.session = Some(session);
                lock_unpoisoned(&self.emitter.shared.status).device_id = Some(id);
                self.rebuild_resampler(rate, ch, self.config.frame_duration_ms);
                true
            }
            Err(err) => {
                warn!("loopback rebind failed (will continue silence padding): {err}");
                false
            }
        }
    }

    fn refresh_config(&mut self) {
        let cfg = lock_unpoisoned(&self.emitter.shared.config).clone();
        let frame_ms = cfg.frame_duration_ms;
        let rate = self.resampler.input_rate_hz();
        let ch = self.resampler.input_channels();
        self.config = cfg;
        self.emitter.frame_duration_ms = frame_ms;
        self.rebuild_resampler(rate, ch, frame_ms);
    }
}

pub(super) fn spawn_worker(args: LoopbackWorkerArgs) -> std::io::Result<TokioWorkerThread> {
    TokioWorkerThread::spawn(
        "emumble-loopback-worker",
        move |stop_flag, stop_notify, config_notify| {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
            else {
                warn!("failed to build loopback worker runtime");
                return;
            };
            rt.block_on(run_worker(args, stop_flag, stop_notify, config_notify));
        },
    )
}

async fn run_worker(
    args: LoopbackWorkerArgs,
    stop_flag: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
    config_notify: Arc<Notify>,
) {
    let out_samples = args.resampler.out_frames_per_packet() * usize::from(LOOPBACK_CHANNELS);
    let follow_default = args.initial_config.device_id.is_none();
    let frame_duration_ms = args.initial_config.frame_duration_ms;
    let mut ctx = WorkerCtx {
        hal: args.hal,
        session: Some(args.initial_session),
        config: args.initial_config,
        raw_rx: args.raw_rx,
        event_rx: args.event_rx,
        resampler: args.resampler,
        emitter: LoopbackEmitter {
            shared: args.shared,
            ring_producer: args.ring_producer,
            frame_duration_ms,
            next_pts_us: 0,
            gain_scratch: vec![0.0; out_samples],
        },
        follow_default,
    };

    let mut next_deadline = tokio::time::Instant::now() + ctx.frame_duration();
    let mut rebind_pending = false;
    let mut next_rebind_at: Option<tokio::time::Instant> = None;
    let mut event_closed = false;
    let mut raw_closed = false;
    let mark_rebind = |next_rebind_at: &mut Option<tokio::time::Instant>| {
        next_rebind_at.get_or_insert_with(|| {
            tokio::time::Instant::now() + Duration::from_millis(REBIND_BACKOFF_MS)
        });
    };

    while !stop_flag.load(Ordering::Acquire) {
        tokio::select! {
            biased;
            _ = stop_notify.notified() => break,
            _ = config_notify.notified() => ctx.refresh_config(),
            maybe_event = ctx.event_rx.recv(), if !event_closed => match maybe_event {
                Some(event) => {
                    let invalidated = matches!(event, LoopbackSessionEvent::DeviceInvalidated { .. });
                    ctx.handle_event(event);
                    if invalidated {
                        if ctx.rebind_session() {
                            event_closed = false;
                            raw_closed = false;
                            rebind_pending = false;
                            next_rebind_at = None;
                        } else {
                            rebind_pending = true;
                            mark_rebind(&mut next_rebind_at);
                        }
                    }
                }
                None => {
                    event_closed = true;
                    ctx.session = None;
                    rebind_pending = true;
                    mark_rebind(&mut next_rebind_at);
                }
            },
            maybe_chunk = ctx.raw_rx.recv(), if !raw_closed => match maybe_chunk {
                Some(chunk) => {
                    if ctx.handle_chunk(chunk) {
                        next_deadline = tokio::time::Instant::now() + ctx.frame_duration();
                    }
                }
                None => {
                    raw_closed = true;
                    ctx.session = None;
                    rebind_pending = true;
                    mark_rebind(&mut next_rebind_at);
                }
            },
            _ = tokio::time::sleep_until(next_deadline) => {
                let step = ctx.frame_duration();
                let now = tokio::time::Instant::now();
                if ctx.config.silence_padding {
                    let out_samples = ctx.out_samples();
                    let mut emitted = 0;
                    while next_deadline <= now && emitted < MAX_SILENCE_CATCHUP_FRAMES {
                        ctx.emitter.emit_silence_frame(out_samples);
                        next_deadline += step;
                        emitted += 1;
                    }
                }
                if next_deadline <= now {
                    next_deadline = now + step;
                }
                if rebind_pending
                    && ctx.session.is_none()
                    && next_rebind_at.is_some_and(|at| now >= at)
                {
                    if ctx.rebind_session() {
                        event_closed = false;
                        raw_closed = false;
                        rebind_pending = false;
                        next_rebind_at = None;
                    } else {
                        next_rebind_at =
                            Some(tokio::time::Instant::now() + Duration::from_millis(REBIND_BACKOFF_MS));
                    }
                }
            }
        }
    }
    ctx.session = None;
}

fn apply_gain_and_mute(src: &[f32], dst: &mut [f32], zero_out: bool, gain: f32) {
    if zero_out {
        dst.fill(0.0);
        return;
    }
    if (gain - 1.0).abs() <= f32::EPSILON {
        for (out_s, &in_s) in dst.iter_mut().zip(src.iter()) {
            *out_s = sanitize_clamped(in_s);
        }
    } else {
        for (out_s, &in_s) in dst.iter_mut().zip(src.iter()) {
            *out_s = sanitize_clamped(if in_s.is_finite() { in_s * gain } else { 0.0 });
        }
    }
}
