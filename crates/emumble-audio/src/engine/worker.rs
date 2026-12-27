//! Real-time 10 ms DSP/mixing worker thread (`"emumble-audio-dsp"`).

mod dsp_loop;
mod speaker_buffers;
mod telemetry;

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;

use self::dsp_loop::{DspContext, StreamSlots};
use self::telemetry::{
    attempt_capture_recovery, attempt_playback_recovery, check_stream_errors, park_timeout,
    publish_snapshots,
};
use super::recovery::{open_capture_slot, open_playback_slot};
use super::state::{SharedEngineState, WorkerCommand};
use crate::traits::{AudioEngineState, AudioStreamConfig};

const TELEMETRY_INTERVAL: Duration = Duration::from_millis(33);
const QUANTUM_10MS: Duration = Duration::from_millis(10);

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
        while self.drain_commands() {
            let now = Instant::now();
            self.dsp_ctx.sync_config(&self.shared);
            if check_stream_errors(&mut self.slots, now) {
                self.refresh_engine_state_and_health();
            }
            let cap_rec = attempt_capture_recovery(&self.shared, &mut self.slots, now);
            let pb_rec = attempt_playback_recovery(
                &self.shared,
                &mut self.slots,
                &mut self.next_playback_tick,
                now,
            );
            if cap_rec || pb_rec {
                self.refresh_engine_state_and_health();
            }
            self.process_audio(now);
            if now.duration_since(self.last_telemetry_at) >= TELEMETRY_INTERVAL {
                self.last_telemetry_at = now;
                publish_snapshots(&self.shared, &self.slots, &self.dsp_ctx, false);
            }
            let timeout = park_timeout(&self.slots, self.next_playback_tick);
            let guard = self.shared.wake_lock.lock().expect("wake lock");
            let _ = self.shared.wake_cv.wait_timeout(guard, timeout);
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
