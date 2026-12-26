//! Loopback worker state machine: resampling, gain/mute, silence padding, and HAL rebind.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::resampler::LoopbackResampler;
use super::ring::LoopbackRingProducer;
use super::state::SharedLoopbackState;
use crate::hal::{ActiveLoopbackSession, LoopbackHal, LoopbackSessionEvent, RawLoopbackChunk};
use crate::traits::{LOOPBACK_CHANNELS, LoopbackAudioConfig};

pub(crate) struct LoopbackWorkerArgs {
    pub(crate) hal: Arc<dyn LoopbackHal>,
    pub(crate) shared: Arc<SharedLoopbackState>,
    pub(crate) initial_session: Box<dyn ActiveLoopbackSession>,
    pub(crate) initial_config: LoopbackAudioConfig,
    pub(crate) raw_rx: mpsc::Receiver<RawLoopbackChunk>,
    pub(crate) event_rx: mpsc::Receiver<LoopbackSessionEvent>,
    pub(crate) ring_producer: LoopbackRingProducer,
    pub(crate) resampler: LoopbackResampler,
}

pub(super) struct WorkerCtx {
    pub(super) hal: Arc<dyn LoopbackHal>,
    pub(super) shared: Arc<SharedLoopbackState>,
    pub(super) session: Option<Box<dyn ActiveLoopbackSession>>,
    pub(super) config: LoopbackAudioConfig,
    pub(super) raw_rx: mpsc::Receiver<RawLoopbackChunk>,
    pub(super) event_rx: mpsc::Receiver<LoopbackSessionEvent>,
    pub(super) ring_producer: LoopbackRingProducer,
    pub(super) resampler: LoopbackResampler,
    pub(super) next_pts_us: u64,
    pub(super) silence_buf: Vec<f32>,
    pub(super) gain_scratch: Vec<f32>,
    pub(super) follow_default: bool,
}

impl WorkerCtx {
    pub(super) fn frame_duration(&self) -> Duration {
        Duration::from_millis(u64::from(self.config.frame_duration_ms))
    }

    fn frame_pts_step_us(&self) -> u64 {
        u64::from(self.config.frame_duration_ms) * 1_000
    }

    pub(super) fn emit_48khz_frame(&mut self, samples_48k_stereo: &[f32], is_silence: bool) {
        let out_samples = self.resampler.out_frames_per_packet() * usize::from(LOOPBACK_CHANNELS);
        if self.gain_scratch.len() != out_samples {
            self.gain_scratch.resize(out_samples, 0.0);
        }
        apply_gain_and_mute(
            samples_48k_stereo,
            &mut self.gain_scratch,
            is_silence || self.shared.muted.load(Ordering::Acquire),
            f32::from_bits(self.shared.gain_bits.load(Ordering::Acquire)),
        );

        let pts_us = self.next_pts_us;
        self.next_pts_us = self.next_pts_us.saturating_add(self.frame_pts_step_us());
        let _ = self.ring_producer.push_interleaved(&self.gain_scratch);

        if let Ok(mut status) = self.shared.status.lock() {
            if is_silence {
                status.silence_frames_emitted = status.silence_frames_emitted.saturating_add(1);
            } else {
                status.captured_frames = status.captured_frames.saturating_add(1);
            }
        }
        let sink = self
            .shared
            .sink
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(Arc::clone));
        if let Some(sink) = sink {
            sink.on_loopback_pcm(&self.gain_scratch, pts_us, is_silence);
        }
    }

    pub(super) fn emit_silence_frame(&mut self) {
        let out_samples = self.resampler.out_frames_per_packet() * usize::from(LOOPBACK_CHANNELS);
        if self.silence_buf.len() != out_samples {
            self.silence_buf.resize(out_samples, 0.0);
        }
        let silence = std::mem::take(&mut self.silence_buf);
        self.emit_48khz_frame(&silence, true);
        self.silence_buf = silence;
    }

    fn rebuild_resampler(&mut self, rate_hz: u32, channels: u16, frame_ms: u32) {
        match self.resampler.reconfigure(rate_hz, channels, frame_ms) {
            Ok(true) => {
                self.shared.native_rate_hz.store(rate_hz, Ordering::Release);
                self.shared
                    .native_channels
                    .store(u32::from(channels), Ordering::Release);
                self.shared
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

    pub(super) fn handle_chunk(&mut self, chunk: RawLoopbackChunk) -> bool {
        if chunk.samples_interleaved.is_empty() {
            return false;
        }
        self.rebuild_resampler(
            chunk.sample_rate_hz,
            chunk.channels,
            self.config.frame_duration_ms,
        );
        let is_silent = chunk.is_silent;
        let mut produced_frames: Vec<Vec<f32>> = Vec::new();
        if let Err(err) = self
            .resampler
            .push_interleaved(&chunk.samples_interleaved, |frame| {
                produced_frames.push(frame.to_vec());
            })
        {
            warn!("failed processing loopback chunk: {err}");
            return false;
        }
        let emitted_any = !produced_frames.is_empty();
        for frame in produced_frames {
            self.emit_48khz_frame(&frame, is_silent);
        }
        emitted_any
    }

    pub(super) fn handle_event(&mut self, event: LoopbackSessionEvent) {
        match event {
            LoopbackSessionEvent::DefaultDeviceChanged {
                device_id,
                sample_rate_hz,
                channels,
            } => {
                if self.follow_default
                    && let Ok(mut status) = self.shared.status.lock()
                {
                    status.device_id = Some(device_id);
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

    pub(super) fn rebind_session(&mut self) -> bool {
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
                if let Ok(mut status) = self.shared.status.lock() {
                    status.device_id = Some(id);
                }
                self.rebuild_resampler(rate, ch, self.config.frame_duration_ms);
                true
            }
            Err(err) => {
                warn!("loopback rebind failed (will continue silence padding): {err}");
                false
            }
        }
    }

    pub(super) fn refresh_config(&mut self) {
        let updated = self.shared.config.lock().ok().map(|guard| guard.clone());
        if let Some(cfg) = updated {
            let frame_ms = cfg.frame_duration_ms;
            let rate = self.resampler.input_rate_hz();
            let ch = self.resampler.input_channels();
            self.config = cfg;
            self.rebuild_resampler(rate, ch, frame_ms);
        }
    }
}

fn apply_gain_and_mute(src: &[f32], dst: &mut [f32], zero_out: bool, gain: f32) {
    if zero_out {
        dst.fill(0.0);
        return;
    }
    if (gain - 1.0).abs() <= f32::EPSILON {
        for (out_s, &in_s) in dst.iter_mut().zip(src.iter()) {
            *out_s = if in_s.is_finite() {
                in_s.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
    } else {
        for (out_s, &in_s) in dst.iter_mut().zip(src.iter()) {
            let scaled = if in_s.is_finite() { in_s * gain } else { 0.0 };
            *out_s = scaled.clamp(-1.0, 1.0);
        }
    }
}
