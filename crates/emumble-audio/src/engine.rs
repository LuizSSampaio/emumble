//! Live cross-platform audio engine backed by an [`AudioHal`] and a 10 ms DSP worker thread.

mod api_impl;
mod recovery;
mod state;
mod worker;

use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use emumble_core::error::EmumbleError;

use self::state::{SharedEngineState, WorkerCommand};
use self::worker::spawn_worker;
use crate::hal::{AudioHal, default_platform_hal};
use crate::ports::{
    AudioEngineHealth, AudioTelemetryListener, AuxiliaryAudioTrack, VoiceCaptureSink,
    VoicePlaybackSource,
};

struct WorkerHandle {
    tx: Sender<WorkerCommand>,
    join: Option<JoinHandle<()>>,
}

/// Real-time [`crate::AudioEngine`] coordinating OS/mock audio HAL streams, 10 ms AEC3/NS/AGC DSP,
/// multi-speaker mixing, level metering, and hot-plug/disconnect recovery.
pub struct LiveAudioEngine {
    shared: Arc<SharedEngineState>,
    worker: Mutex<Option<WorkerHandle>>,
}

impl LiveAudioEngine {
    /// Creates a `LiveAudioEngine` using the default platform HAL (`CpalAudioHal`).
    pub fn new() -> Result<Self, EmumbleError> {
        let hal = default_platform_hal()?;
        Ok(Self::with_hal(hal))
    }

    /// Creates a `LiveAudioEngine` backed by the provided [`AudioHal`] (e.g. `MockAudioHal`).
    pub fn with_hal(hal: Arc<dyn AudioHal>) -> Self {
        Self {
            shared: Arc::new(SharedEngineState::new(hal)),
            worker: Mutex::new(None),
        }
    }

    /// Attaches a decoded speaker frame pull source for multi-speaker mixing and AEC3 render feed.
    pub fn with_playback_source(self, source: Arc<dyn VoicePlaybackSource>) -> Self {
        *self.shared.playback_source.lock().expect("pb src") = Some(source);
        self.shared.ports_generation.fetch_add(1, Ordering::Release);
        self
    }

    /// Attaches a processed 48 kHz mono 10 ms capture frame sink.
    pub fn with_capture_sink(self, sink: Arc<dyn VoiceCaptureSink>) -> Self {
        *self.shared.capture_sink.lock().expect("cap sink") = Some(sink);
        self.shared.ports_generation.fetch_add(1, Ordering::Release);
        self
    }

    /// Attaches a throttled meter/mixer/health telemetry listener.
    pub fn with_telemetry_listener(self, listener: Arc<dyn AudioTelemetryListener>) -> Self {
        *self.shared.telemetry_listener.lock().expect("tel") = Some(listener);
        self.shared.ports_generation.fetch_add(1, Ordering::Release);
        self
    }

    /// Registers an initial auxiliary 48 kHz stereo playback track (e.g. screen-share audio).
    pub fn with_auxiliary_track(self, track: Arc<dyn AuxiliaryAudioTrack>) -> Self {
        self.add_auxiliary_track(track);
        self
    }

    /// Dynamically registers or replaces an auxiliary 48 kHz stereo playback track.
    pub fn add_auxiliary_track(&self, track: Arc<dyn AuxiliaryAudioTrack>) {
        let mut tracks = self.shared.aux_tracks.lock().expect("aux");
        tracks.retain(|existing| existing.track_id() != track.track_id());
        tracks.push(track);
        self.shared.aux_generation.fetch_add(1, Ordering::Release);
    }

    /// Removes an auxiliary playback track by `track_id`, returning `true` if removed.
    pub fn remove_auxiliary_track(&self, track_id: &str) -> bool {
        let mut tracks = self.shared.aux_tracks.lock().expect("aux");
        let before = tracks.len();
        tracks.retain(|existing| existing.track_id() != track_id);
        let removed = tracks.len() < before;
        if removed {
            self.shared.aux_generation.fetch_add(1, Ordering::Release);
        }
        removed
    }

    /// Clears all per-participant mixer gain and mute overrides.
    pub fn clear_participant_overrides(&self) {
        self.shared
            .participant_overrides
            .lock()
            .expect("overrides")
            .clear();
        self.shared
            .mixer_snapshot
            .lock()
            .expect("mixer")
            .channels
            .clear();
        self.shared
            .clear_overrides_seq
            .fetch_add(1, Ordering::Release);
        self.shared
            .overrides_generation
            .fetch_add(1, Ordering::Release);
    }

    /// Configures whether pinned-device disconnect recovery falls back to default after 1 s.
    pub fn set_fallback_to_default_on_disconnect(&self, enabled: bool) {
        self.shared
            .fallback_to_default_on_disconnect
            .store(enabled, Ordering::Release);
    }

    /// Returns the latest engine health snapshot.
    pub fn health_snapshot(&self) -> AudioEngineHealth {
        self.shared.health_snapshot.lock().expect("health").clone()
    }

    fn worker_sender(&self) -> Sender<WorkerCommand> {
        let mut guard = self.worker.lock().expect("worker lock");
        if let Some(handle) = guard.as_ref() {
            return handle.tx.clone();
        }
        let (tx, join) = spawn_worker(Arc::clone(&self.shared));
        let tx_clone = tx.clone();
        *guard = Some(WorkerHandle {
            tx,
            join: Some(join),
        });
        tx_clone
    }

    fn existing_worker_sender(&self) -> Option<Sender<WorkerCommand>> {
        self.worker
            .lock()
            .expect("worker lock")
            .as_ref()
            .map(|h| h.tx.clone())
    }
}

impl Drop for LiveAudioEngine {
    fn drop(&mut self) {
        let mut guard = self.worker.lock().expect("worker lock");
        if let Some(mut handle) = guard.take() {
            let _ = handle.tx.send(WorkerCommand::Shutdown);
            self.shared.wake_worker();
            if let Some(join) = handle.join.take() {
                let _ = join.join();
            }
        }
    }
}
