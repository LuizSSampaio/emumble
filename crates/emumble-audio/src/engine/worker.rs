//! Real-time 10 ms DSP/mixing worker thread (`"emumble-audio-dsp"`) and snapshot publishing.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;
use emumble_core::lock_unpoisoned;

use super::dsp_loop::{DspContext, StreamSlots};
use super::recovery::{
    attempt_recovery, check_stream_errors, open_capture_slot, open_playback_slot,
};
use super::{SharedEngineState, WorkerCommand};
use crate::ports::AudioEngineHealth;
use crate::traits::{
    AudioCaptureStatus, AudioEngineState, AudioMeterSnapshot, AudioPlaybackStatus,
    AudioStreamConfig,
};

const TELEMETRY_INTERVAL: Duration = Duration::from_millis(33);
pub(super) const QUANTUM_10MS: Duration = Duration::from_millis(10);

pub(super) fn spawn_worker(
    shared: Arc<SharedEngineState>,
) -> (Sender<WorkerCommand>, JoinHandle<()>) {
    let (tx, rx) = mpsc::channel();
    let handle = thread::Builder::new()
        .name("emumble-audio-dsp".to_owned())
        .spawn(move || WorkerRuntime::new(shared, rx).run())
        .expect("spawn emumble-audio-dsp worker");
    (tx, handle)
}

struct WorkerRuntime {
    shared: Arc<SharedEngineState>,
    rx: Receiver<WorkerCommand>,
    slots: StreamSlots,
    dsp_ctx: DspContext,
    next_playback_tick: Instant,
    last_telemetry_at: Instant,
}

impl WorkerRuntime {
    fn new(shared: Arc<SharedEngineState>, rx: Receiver<WorkerCommand>) -> Self {
        let now = Instant::now();
        let dsp_ctx = DspContext::new(&shared);
        Self {
            shared,
            rx,
            slots: StreamSlots::default(),
            dsp_ctx,
            next_playback_tick: now + QUANTUM_10MS,
            last_telemetry_at: now,
        }
    }

    fn run(mut self) {
        loop {
            self.dsp_ctx.sync_config(&self.shared);
            if !self.drain_commands() {
                break;
            }
            let now = Instant::now();
            if check_stream_errors(&mut self.slots, now) {
                self.refresh_engine_state_and_health();
            }
            if attempt_recovery(
                &self.shared,
                &mut self.slots,
                &mut self.next_playback_tick,
                now,
            ) {
                self.refresh_engine_state_and_health();
            }
            self.process_audio(now);
            if now.duration_since(self.last_telemetry_at) >= TELEMETRY_INTERVAL {
                self.last_telemetry_at = now;
                publish_snapshots(&self.shared, &self.slots, &self.dsp_ctx, false);
            }
            let timeout = park_timeout(&self.slots, self.next_playback_tick);
            let mut pending = lock_unpoisoned(&self.shared.wake_lock);
            if !*pending {
                pending = self
                    .shared
                    .wake_cv
                    .wait_timeout(pending, timeout)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            *pending = false;
        }
        self.teardown_all();
    }

    fn drain_commands(&mut self) -> bool {
        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                WorkerCommand::StartCapture { config, reply } => {
                    let res = self.handle_start_capture(config);
                    let _ = reply.send(res);
                }
                WorkerCommand::StopCapture { reply } => {
                    self.handle_stop_capture();
                    let _ = reply.send(Ok(()));
                }
                WorkerCommand::StartPlayback { config, reply } => {
                    let res = self.handle_start_playback(config);
                    let _ = reply.send(res);
                }
                WorkerCommand::StopPlayback { reply } => {
                    self.handle_stop_playback();
                    let _ = reply.send(Ok(()));
                }
                WorkerCommand::Shutdown => return false,
            }
        }
        true
    }

    fn handle_start_capture(&mut self, config: AudioStreamConfig) -> Result<(), EmumbleError> {
        self.slots.retire_capture();
        self.slots.desired_capture = Some(config.clone());
        self.slots.capture_recovery = None;
        self.slots.last_fallback_note = None;
        match open_capture_slot(&self.shared, &config, config.device_id.as_deref()) {
            Ok(slot) => {
                self.slots.capture = Some(slot);
                self.refresh_engine_state_and_health();
                Ok(())
            }
            Err(err) => {
                self.slots.desired_capture = None;
                self.refresh_engine_state_and_health();
                Err(err)
            }
        }
    }

    fn handle_stop_capture(&mut self) {
        self.slots.retire_capture();
        self.slots.desired_capture = None;
        self.slots.capture_recovery = None;
        self.dsp_ctx.reset_capture_state();
        self.refresh_engine_state_and_health();
    }

    fn handle_start_playback(&mut self, config: AudioStreamConfig) -> Result<(), EmumbleError> {
        self.slots.retire_playback();
        self.slots.desired_playback = Some(config.clone());
        self.slots.playback_recovery = None;
        self.slots.last_fallback_note = None;
        match open_playback_slot(&self.shared, &config, config.device_id.as_deref()) {
            Ok(slot) => {
                self.slots.playback = Some(slot);
                self.next_playback_tick = Instant::now() + QUANTUM_10MS;
                self.refresh_engine_state_and_health();
                Ok(())
            }
            Err(err) => {
                self.slots.desired_playback = None;
                self.refresh_engine_state_and_health();
                Err(err)
            }
        }
    }

    fn handle_stop_playback(&mut self) {
        self.slots.retire_playback();
        self.slots.desired_playback = None;
        self.slots.playback_recovery = None;
        self.dsp_ctx.reset_playback_state();
        self.refresh_engine_state_and_health();
    }

    fn process_audio(&mut self, now: Instant) {
        if self.slots.capture.is_some() {
            self.dsp_ctx.process_capture_driven(&mut self.slots);
            self.next_playback_tick = now + QUANTUM_10MS;
        } else if self.slots.playback.is_some() {
            let mut ticks = 0;
            while now >= self.next_playback_tick && ticks < 3 {
                self.dsp_ctx.step_render_10ms(self.slots.playback.as_mut());
                self.next_playback_tick += QUANTUM_10MS;
                ticks += 1;
            }
            if now >= self.next_playback_tick {
                self.next_playback_tick = now + QUANTUM_10MS;
            }
        }
    }

    fn refresh_engine_state_and_health(&self) {
        let state =
            if self.slots.capture_recovery.is_some() || self.slots.playback_recovery.is_some() {
                AudioEngineState::Degraded
            } else if self.slots.capture.is_some() || self.slots.playback.is_some() {
                AudioEngineState::Running
            } else {
                AudioEngineState::Stopped
            };
        self.shared.set_engine_state(state);
        publish_snapshots(&self.shared, &self.slots, &self.dsp_ctx, true);
    }

    fn teardown_all(&mut self) {
        self.slots.retire_capture();
        self.slots.retire_playback();
        self.slots.desired_capture = None;
        self.slots.desired_playback = None;
        self.slots.capture_recovery = None;
        self.slots.playback_recovery = None;
        self.shared.set_engine_state(AudioEngineState::Stopped);
        publish_snapshots(&self.shared, &self.slots, &self.dsp_ctx, true);
    }
}

fn publish_snapshots(
    shared: &SharedEngineState,
    slots: &StreamSlots,
    dsp_ctx: &DspContext,
    notify_health: bool,
) {
    let (out_rms, out_peak, limiter_engaged) = dsp_ctx.mixer.output_levels();
    let meter = AudioMeterSnapshot {
        input_rms: dsp_ctx.last_input_rms,
        input_peak: dsp_ctx.last_input_peak,
        output_rms: out_rms,
        output_peak: out_peak,
        transmitting: dsp_ctx.last_gate.transmitting,
    };
    let mixer_snap = dsp_ctx.mixer.snapshot();
    let (cap_overruns, cap_underruns) = slots.capture_counters();
    let pb_underruns = slots.playback_underruns();

    let cap_status = AudioCaptureStatus {
        active: slots.capture.is_some(),
        device_id: slots.capture.as_ref().map(|s| s.stream.device_id.clone()),
        config: slots
            .capture
            .as_ref()
            .map(|s| s.stream.negotiated_config.clone())
            .unwrap_or_else(AudioStreamConfig::default_capture),
        ptt_active: dsp_ctx.last_gate.ptt_active,
        vad_open: dsp_ctx.last_gate.vad_open,
        transmitting: dsp_ctx.last_gate.transmitting,
        underrun_count: cap_underruns,
        overrun_count: cap_overruns,
    };
    let pb_status = AudioPlaybackStatus {
        active: slots.playback.is_some(),
        device_id: slots.playback.as_ref().map(|s| s.stream.device_id.clone()),
        config: slots
            .playback
            .as_ref()
            .map(|s| s.stream.negotiated_config.clone())
            .unwrap_or_else(AudioStreamConfig::default_playback),
        underrun_count: pb_underruns,
        limiter_engaged,
    };

    let state = shared.engine_state();
    let last_error = slots
        .capture_recovery
        .as_ref()
        .map(|r| r.last_error.clone())
        .or_else(|| {
            slots
                .playback_recovery
                .as_ref()
                .map(|r| r.last_error.clone())
        })
        .or_else(|| slots.last_fallback_note.clone());

    let health = AudioEngineHealth {
        running: matches!(
            state,
            AudioEngineState::Running | AudioEngineState::Degraded
        ),
        degraded: state == AudioEngineState::Degraded,
        active_input_device: cap_status.device_id.clone(),
        active_output_device: pb_status.device_id.clone(),
        capture_active: cap_status.active,
        playback_active: pb_status.active,
        underrun_count: pb_underruns + cap_underruns,
        overrun_count: cap_overruns,
        last_error,
    };

    *lock_unpoisoned(&shared.meter_snapshot) = meter;
    *lock_unpoisoned(&shared.mixer_snapshot) = mixer_snap.clone();
    *lock_unpoisoned(&shared.capture_status) = cap_status;
    *lock_unpoisoned(&shared.playback_status) = pb_status;
    *lock_unpoisoned(&shared.health_snapshot) = health.clone();

    if let Some(listener) = &dsp_ctx.cached_telemetry {
        listener.on_meter(meter);
        listener.on_mixer(mixer_snap);
        if notify_health {
            listener.on_health(health);
        }
    }
}

fn park_timeout(slots: &StreamSlots, next_playback_tick: Instant) -> Duration {
    if slots.capture.is_some() {
        Duration::from_millis(2)
    } else if slots.playback.is_some() {
        next_playback_tick
            .saturating_duration_since(Instant::now())
            .clamp(Duration::from_millis(1), Duration::from_millis(10))
    } else if slots.capture_recovery.is_some() || slots.playback_recovery.is_some() {
        Duration::from_millis(15)
    } else {
        Duration::from_millis(25)
    }
}
