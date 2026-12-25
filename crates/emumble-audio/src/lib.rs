//! Audio device I/O, multi-speaker mixer, and voice DSP boundary.
//!
//! Phase 1 provides the decoupled trait, DTO, validation, and `target_os` platform seam
//! contracts; concrete device capture/playback, lock-free ring buffers, PTT/VAD, and
//! AEC3/NS/AGC processing land in Phase 3 (`#6`, `#7`).

pub mod platform;
mod stub;
#[cfg(test)]
mod tests;
pub mod traits;

pub use platform::{
    AudioBackendKind, AudioCaptureBackend, AudioPlatformInfo, AudioPlaybackBackend,
    current_platform_audio_info,
};
pub use stub::StubAudioEngine;
pub use traits::{
    AudioCaptureStatus, AudioDeviceDirection, AudioDeviceInfo, AudioDirection, AudioDspParams,
    AudioEngine, AudioEngineState, AudioError, AudioMeterSnapshot, AudioMixerSnapshot,
    AudioPlaybackStatus, AudioStreamConfig, AudioTransmissionMode, DEFAULT_GAIN, INTERNAL_FRAME_MS,
    INTERNAL_FRAME_SAMPLES_MONO, INTERNAL_SAMPLE_RATE_HZ, MAX_CHANNELS, MAX_GAIN, MAX_HOLD_MS,
    MAX_SAMPLE_RATE_HZ, MAX_VAD_THRESHOLD_DB, MIN_GAIN, MIN_SAMPLE_RATE_HZ, MIN_VAD_THRESHOLD_DB,
    MixerChannelState, MixerParticipantGain, SampleFormat, clamp_finite_gain, validate_channels,
    validate_device_id, validate_gain, validate_hold_ms, validate_sample_rate,
    validate_vad_threshold_db,
};
