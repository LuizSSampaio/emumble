//! Audio device DTOs, stream/DSP validation, mixer snapshots, and service trait contracts.

mod service;
mod stream;
mod validation;

pub use service::{
    AudioEngine, AudioMeterSnapshot, AudioMixerSnapshot, MixerChannelState, MixerParticipantGain,
};
pub use stream::{
    AudioCaptureStatus, AudioDeviceDirection, AudioDeviceInfo, AudioDirection, AudioDspParams,
    AudioEngineState, AudioPlaybackStatus, AudioStreamConfig, AudioTransmissionMode, SampleFormat,
};
pub use validation::{
    AudioError, DEFAULT_GAIN, INTERNAL_FRAME_MS, INTERNAL_FRAME_SAMPLES_MONO,
    INTERNAL_SAMPLE_RATE_HZ, MAX_CHANNELS, MAX_GAIN, MAX_HOLD_MS, MAX_SAMPLE_RATE_HZ,
    MAX_VAD_THRESHOLD_DB, MIN_GAIN, MIN_SAMPLE_RATE_HZ, MIN_VAD_THRESHOLD_DB, clamp_finite_gain,
    validate_channels, validate_device_id, validate_gain, validate_hold_ms, validate_sample_rate,
    validate_vad_threshold_db,
};
