//! Live cross-platform audio engine backed by an [`AudioHal`] and a 10 ms DSP worker thread.

mod dsp_loop;
mod recovery;
mod worker;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use emumble_core::error::EmumbleError;
use emumble_core::ids::UserKey;
use emumble_core::lock_unpoisoned;

use self::worker::spawn_worker;
use crate::hal::{AudioHal, default_platform_hal};
use crate::platform::AudioPlatformInfo;
use crate::ports::{
    AudioEngineHealth, AudioTelemetryListener, AuxiliaryAudioTrack, VoiceCaptureSink,
    VoicePlaybackSource,
};
use crate::traits::{
    AudioCaptureStatus, AudioDeviceInfo, AudioDirection, AudioDspParams, AudioEngine,
    AudioEngineState, AudioError, AudioMeterSnapshot, AudioMixerSnapshot, AudioPlaybackStatus,
    AudioStreamConfig, DEFAULT_GAIN, MixerChannelState, MixerParticipantGain, validate_gain,
};

enum WorkerCommand {
    StartCapture {
        config: AudioStreamConfig,
        reply: SyncSender<Result<(), EmumbleError>>,
    },
    StopCapture {
        reply: SyncSender<Result<(), EmumbleError>>,
    },
    StartPlayback {
        config: AudioStreamConfig,
        reply: SyncSender<Result<(), EmumbleError>>,
    },
    StopPlayback {
        reply: SyncSender<Result<(), EmumbleError>>,
    },
    Shutdown,
}

fn encode_state(state: AudioEngineState) -> u8 {
    match state {
        AudioEngineState::Stopped => 0,
        AudioEngineState::Starting => 1,
        AudioEngineState::Running => 2,
        AudioEngineState::Degraded => 3,
        AudioEngineState::Stopping => 4,
    }
}

fn decode_state(val: u8) -> AudioEngineState {
    match val {
        1 => AudioEngineState::Starting,
        2 => AudioEngineState::Running,
        3 => AudioEngineState::Degraded,
        4 => AudioEngineState::Stopping,
        _ => AudioEngineState::Stopped,
    }
}

struct SharedEngineState {
    hal: Arc<dyn AudioHal>,
    state: AtomicU8,
    ptt_held: AtomicBool,
    self_muted: AtomicBool,
    self_deafened: AtomicBool,
    master_gain_bits: AtomicU32,
    fallback_to_default_on_disconnect: AtomicBool,

    dsp_generation: AtomicU64,
    overrides_generation: AtomicU64,
    clear_overrides_seq: AtomicU64,
    ports_generation: AtomicU64,
    aux_generation: AtomicU64,

    dsp_params: Mutex<AudioDspParams>,
    participant_overrides: Mutex<Vec<MixerParticipantGain>>,
    playback_source: Mutex<Option<Arc<dyn VoicePlaybackSource>>>,
    capture_sink: Mutex<Option<Arc<dyn VoiceCaptureSink>>>,
    telemetry_listener: Mutex<Option<Arc<dyn AudioTelemetryListener>>>,
    aux_tracks: Mutex<Vec<Arc<dyn AuxiliaryAudioTrack>>>,

    meter_snapshot: Mutex<AudioMeterSnapshot>,
    mixer_snapshot: Mutex<AudioMixerSnapshot>,
    capture_status: Mutex<AudioCaptureStatus>,
    playback_status: Mutex<AudioPlaybackStatus>,
    health_snapshot: Mutex<AudioEngineHealth>,

    wake_lock: Mutex<bool>,
    wake_cv: Condvar,
}

impl SharedEngineState {
    fn new(hal: Arc<dyn AudioHal>) -> Self {
        Self {
            hal,
            state: AtomicU8::new(encode_state(AudioEngineState::Stopped)),
            ptt_held: AtomicBool::new(false),
            self_muted: AtomicBool::new(false),
            self_deafened: AtomicBool::new(false),
            master_gain_bits: AtomicU32::new(DEFAULT_GAIN.to_bits()),
            fallback_to_default_on_disconnect: AtomicBool::new(true),
            dsp_generation: AtomicU64::new(0),
            overrides_generation: AtomicU64::new(0),
            clear_overrides_seq: AtomicU64::new(0),
            ports_generation: AtomicU64::new(0),
            aux_generation: AtomicU64::new(0),
            dsp_params: Mutex::new(AudioDspParams::default()),
            participant_overrides: Mutex::new(Vec::new()),
            playback_source: Mutex::new(None),
            capture_sink: Mutex::new(None),
            telemetry_listener: Mutex::new(None),
            aux_tracks: Mutex::new(Vec::new()),
            meter_snapshot: Mutex::new(AudioMeterSnapshot::default()),
            mixer_snapshot: Mutex::new(AudioMixerSnapshot::default()),
            capture_status: Mutex::new(AudioCaptureStatus::default()),
            playback_status: Mutex::new(AudioPlaybackStatus::default()),
            health_snapshot: Mutex::new(AudioEngineHealth::default()),
            wake_lock: Mutex::new(false),
            wake_cv: Condvar::new(),
        }
    }

    fn set_engine_state(&self, state: AudioEngineState) {
        self.state.store(encode_state(state), Ordering::Release);
    }

    fn engine_state(&self) -> AudioEngineState {
        decode_state(self.state.load(Ordering::Acquire))
    }

    fn master_gain(&self) -> f32 {
        f32::from_bits(self.master_gain_bits.load(Ordering::Acquire))
    }

    fn wake_worker(&self) {
        let mut pending = lock_unpoisoned(&self.wake_lock);
        *pending = true;
        self.wake_cv.notify_one();
    }
}

struct WorkerHandle {
    tx: Sender<WorkerCommand>,
    join: Option<JoinHandle<()>>,
}

/// Real-time [`AudioEngine`] coordinating OS/mock audio HAL streams, 10 ms AEC3/NS/AGC DSP,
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
        *lock_unpoisoned(&self.shared.playback_source) = Some(source);
        self.shared.ports_generation.fetch_add(1, Ordering::Release);
        self
    }

    /// Attaches a processed 48 kHz mono 10 ms capture frame sink.
    pub fn with_capture_sink(self, sink: Arc<dyn VoiceCaptureSink>) -> Self {
        *lock_unpoisoned(&self.shared.capture_sink) = Some(sink);
        self.shared.ports_generation.fetch_add(1, Ordering::Release);
        self
    }

    /// Attaches a throttled meter/mixer/health telemetry listener.
    pub fn with_telemetry_listener(self, listener: Arc<dyn AudioTelemetryListener>) -> Self {
        *lock_unpoisoned(&self.shared.telemetry_listener) = Some(listener);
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
        let mut tracks = lock_unpoisoned(&self.shared.aux_tracks);
        tracks.retain(|existing| existing.track_id() != track.track_id());
        tracks.push(track);
        self.shared.aux_generation.fetch_add(1, Ordering::Release);
    }

    /// Removes an auxiliary playback track by `track_id`, returning `true` if removed.
    pub fn remove_auxiliary_track(&self, track_id: &str) -> bool {
        let mut tracks = lock_unpoisoned(&self.shared.aux_tracks);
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
        lock_unpoisoned(&self.shared.participant_overrides).clear();
        lock_unpoisoned(&self.shared.mixer_snapshot)
            .channels
            .clear();
        self.shared
            .clear_overrides_seq
            .fetch_add(1, Ordering::Release);
        self.shared
            .overrides_generation
            .fetch_add(1, Ordering::Release);
        self.shared.wake_worker();
    }

    /// Configures whether pinned-device disconnect recovery falls back to default after 1 s.
    pub fn set_fallback_to_default_on_disconnect(&self, enabled: bool) {
        self.shared
            .fallback_to_default_on_disconnect
            .store(enabled, Ordering::Release);
    }

    /// Returns the latest engine health snapshot.
    pub fn health_snapshot(&self) -> AudioEngineHealth {
        lock_unpoisoned(&self.shared.health_snapshot).clone()
    }

    fn worker_sender(&self) -> Sender<WorkerCommand> {
        let mut guard = lock_unpoisoned(&self.worker);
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
        lock_unpoisoned(&self.worker).as_ref().map(|h| h.tx.clone())
    }

    fn update_participant_override(
        &self,
        user: &UserKey,
        gain: Option<f32>,
        muted: Option<bool>,
    ) -> Result<(), EmumbleError> {
        let validated_gain = gain.map(validate_gain).transpose()?;
        {
            let mut list = lock_unpoisoned(&self.shared.participant_overrides);
            if let Some(entry) = list.iter_mut().find(|e| &e.user == user) {
                if let Some(g) = validated_gain {
                    entry.gain = g;
                }
                if let Some(m) = muted {
                    entry.muted = m;
                }
            } else {
                list.push(MixerParticipantGain::new(
                    user.clone(),
                    validated_gain.unwrap_or(DEFAULT_GAIN),
                    muted.unwrap_or(false),
                )?);
            }
        }
        {
            let mut snap = lock_unpoisoned(&self.shared.mixer_snapshot);
            if let Some(ch) = snap.channels.iter_mut().find(|c| &c.user == user) {
                if let Some(g) = validated_gain {
                    ch.gain = g;
                }
                if let Some(m) = muted {
                    ch.muted = m;
                }
            } else {
                snap.channels.push(MixerChannelState {
                    user: user.clone(),
                    gain: validated_gain.unwrap_or(DEFAULT_GAIN),
                    muted: muted.unwrap_or(false),
                    speaking: false,
                    rms: 0.0,
                    peak: 0.0,
                });
            }
        }
        self.shared
            .overrides_generation
            .fetch_add(1, Ordering::Release);
        self.shared.wake_worker();
        Ok(())
    }

    fn send_start_cmd(
        &self,
        config: AudioStreamConfig,
        make_cmd: impl FnOnce(AudioStreamConfig, SyncSender<Result<(), EmumbleError>>) -> WorkerCommand,
    ) -> Result<(), EmumbleError> {
        config.validate()?;
        let tx = self.worker_sender();
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        tx.send(make_cmd(config, reply_tx))
            .map_err(|_| AudioError::InvalidState("audio worker stopped".to_owned()))?;
        self.shared.wake_worker();
        reply_rx
            .recv()
            .map_err(|_| AudioError::InvalidState("audio worker dropped reply".to_owned()))?
    }

    fn send_stop_cmd(
        &self,
        make_cmd: impl FnOnce(SyncSender<Result<(), EmumbleError>>) -> WorkerCommand,
    ) -> Result<(), EmumbleError> {
        let Some(tx) = self.existing_worker_sender() else {
            return Ok(());
        };
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if tx.send(make_cmd(reply_tx)).is_err() {
            return Ok(());
        }
        self.shared.wake_worker();
        reply_rx.recv().unwrap_or(Ok(()))
    }
}

impl AudioEngine for LiveAudioEngine {
    fn list_devices(
        &self,
        direction: AudioDirection,
    ) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
        self.shared.hal.enumerate_devices(direction)
    }

    fn meter_snapshot(&self) -> AudioMeterSnapshot {
        *lock_unpoisoned(&self.shared.meter_snapshot)
    }

    fn set_self_muted(&self, muted: bool) -> Result<(), EmumbleError> {
        self.shared.self_muted.store(muted, Ordering::Release);
        lock_unpoisoned(&self.shared.mixer_snapshot).self_muted = muted;
        self.shared.wake_worker();
        Ok(())
    }

    fn set_self_deafened(&self, deafened: bool) -> Result<(), EmumbleError> {
        self.shared.self_deafened.store(deafened, Ordering::Release);
        lock_unpoisoned(&self.shared.mixer_snapshot).self_deafened = deafened;
        self.shared.wake_worker();
        Ok(())
    }

    fn engine_state(&self) -> AudioEngineState {
        self.shared.engine_state()
    }

    fn capture_status(&self) -> AudioCaptureStatus {
        lock_unpoisoned(&self.shared.capture_status).clone()
    }

    fn playback_status(&self) -> AudioPlaybackStatus {
        lock_unpoisoned(&self.shared.playback_status).clone()
    }

    fn mixer_snapshot(&self) -> AudioMixerSnapshot {
        lock_unpoisoned(&self.shared.mixer_snapshot).clone()
    }

    fn set_master_gain(&self, gain: f32) -> Result<(), EmumbleError> {
        let gain = validate_gain(gain)?;
        self.shared
            .master_gain_bits
            .store(gain.to_bits(), Ordering::Release);
        lock_unpoisoned(&self.shared.mixer_snapshot).master_gain = gain;
        self.shared.wake_worker();
        Ok(())
    }

    fn set_participant_gain(&self, user: &UserKey, gain: f32) -> Result<(), EmumbleError> {
        self.update_participant_override(user, Some(gain), None)
    }

    fn set_participant_muted(&self, user: &UserKey, muted: bool) -> Result<(), EmumbleError> {
        self.update_participant_override(user, None, Some(muted))
    }

    fn set_ptt_active(&self, active: bool) -> Result<(), EmumbleError> {
        self.shared.ptt_held.store(active, Ordering::Release);
        self.shared.wake_worker();
        Ok(())
    }

    fn configure_dsp(&self, params: AudioDspParams) -> Result<(), EmumbleError> {
        params.validate()?;
        *lock_unpoisoned(&self.shared.dsp_params) = params;
        self.shared.dsp_generation.fetch_add(1, Ordering::Release);
        self.shared.wake_worker();
        Ok(())
    }

    fn start_capture(&self, config: AudioStreamConfig) -> Result<(), EmumbleError> {
        self.send_start_cmd(config, |config, reply| WorkerCommand::StartCapture {
            config,
            reply,
        })
    }

    fn stop_capture(&self) -> Result<(), EmumbleError> {
        self.send_stop_cmd(|reply| WorkerCommand::StopCapture { reply })
    }

    fn start_playback(&self, config: AudioStreamConfig) -> Result<(), EmumbleError> {
        self.send_start_cmd(config, |config, reply| WorkerCommand::StartPlayback {
            config,
            reply,
        })
    }

    fn stop_playback(&self) -> Result<(), EmumbleError> {
        self.send_stop_cmd(|reply| WorkerCommand::StopPlayback { reply })
    }

    fn backend_info(&self) -> AudioPlatformInfo {
        self.shared.hal.platform_info()
    }
}

impl Drop for LiveAudioEngine {
    fn drop(&mut self) {
        let mut guard = lock_unpoisoned(&self.worker);
        if let Some(mut handle) = guard.take() {
            let _ = handle.tx.send(WorkerCommand::Shutdown);
            self.shared.wake_worker();
            if let Some(join) = handle.join.take() {
                let _ = join.join();
            }
        }
    }
}
