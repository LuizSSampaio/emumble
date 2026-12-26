//! Shared atomic and snapshotted state bridging `LiveAudioEngine` and its DSP worker thread.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Condvar, Mutex};

use emumble_core::error::EmumbleError;

use crate::hal::AudioHal;
use crate::ports::{
    AudioEngineHealth, AudioTelemetryListener, AuxiliaryAudioTrack, VoiceCaptureSink,
    VoicePlaybackSource,
};
use crate::traits::{
    AudioCaptureStatus, AudioDspParams, AudioEngineState, AudioMeterSnapshot, AudioMixerSnapshot,
    AudioPlaybackStatus, AudioStreamConfig, DEFAULT_GAIN, MixerParticipantGain,
};

pub(super) enum WorkerCommand {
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

pub(super) fn encode_state(state: AudioEngineState) -> u8 {
    match state {
        AudioEngineState::Stopped => 0,
        AudioEngineState::Starting => 1,
        AudioEngineState::Running => 2,
        AudioEngineState::Degraded => 3,
        AudioEngineState::Stopping => 4,
    }
}

pub(super) fn decode_state(val: u8) -> AudioEngineState {
    match val {
        1 => AudioEngineState::Starting,
        2 => AudioEngineState::Running,
        3 => AudioEngineState::Degraded,
        4 => AudioEngineState::Stopping,
        _ => AudioEngineState::Stopped,
    }
}

pub(super) struct SharedEngineState {
    pub hal: Arc<dyn AudioHal>,
    pub state: AtomicU8,
    pub ptt_held: AtomicBool,
    pub self_muted: AtomicBool,
    pub self_deafened: AtomicBool,
    pub master_gain_bits: AtomicU32,
    pub fallback_to_default_on_disconnect: AtomicBool,

    pub dsp_generation: AtomicU64,
    pub overrides_generation: AtomicU64,
    pub clear_overrides_seq: AtomicU64,
    pub ports_generation: AtomicU64,
    pub aux_generation: AtomicU64,

    pub dsp_params: Mutex<AudioDspParams>,
    pub participant_overrides: Mutex<Vec<MixerParticipantGain>>,
    pub playback_source: Mutex<Option<Arc<dyn VoicePlaybackSource>>>,
    pub capture_sink: Mutex<Option<Arc<dyn VoiceCaptureSink>>>,
    pub telemetry_listener: Mutex<Option<Arc<dyn AudioTelemetryListener>>>,
    pub aux_tracks: Mutex<Vec<Arc<dyn AuxiliaryAudioTrack>>>,

    pub meter_snapshot: Mutex<AudioMeterSnapshot>,
    pub mixer_snapshot: Mutex<AudioMixerSnapshot>,
    pub capture_status: Mutex<AudioCaptureStatus>,
    pub playback_status: Mutex<AudioPlaybackStatus>,
    pub health_snapshot: Mutex<AudioEngineHealth>,

    pub wake_lock: Mutex<()>,
    pub wake_cv: Condvar,
}

impl SharedEngineState {
    pub(super) fn new(hal: Arc<dyn AudioHal>) -> Self {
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
            wake_lock: Mutex::new(()),
            wake_cv: Condvar::new(),
        }
    }

    pub(super) fn set_engine_state(&self, state: AudioEngineState) {
        self.state.store(encode_state(state), Ordering::Release);
    }

    pub(super) fn engine_state(&self) -> AudioEngineState {
        decode_state(self.state.load(Ordering::Acquire))
    }

    pub(super) fn master_gain(&self) -> f32 {
        f32::from_bits(self.master_gain_bits.load(Ordering::Acquire))
    }

    pub(super) fn wake_worker(&self) {
        let _guard = self.wake_lock.lock().expect("wake lock");
        self.wake_cv.notify_one();
    }
}
