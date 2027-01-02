//! Audio device I/O, multi-speaker mixer, and voice DSP boundary.
//!
//! Provides the decoupled trait, DTO, validation, HAL, mock, and platform metadata contracts
//! backed by `cpal` (PipeWire/PulseAudio/ALSA on Linux, WASAPI on Windows), lock-free SPSC rings,
//! `rubato` resampling, PTT/VAD gating, and `sonora` AEC3/NS/AGC processing.

pub mod dsp;
pub mod engine;
pub mod hal;
pub mod mixer;
pub mod mock;
pub mod platform;
pub mod ports;
pub mod resample;
pub mod ring;
mod stub;
#[cfg(test)]
mod tests;
pub mod traits;

pub use dsp::{PttGate, TransmissionGate, TransmissionGateStatus, VadGate, VoiceDspPipeline};
pub use engine::LiveAudioEngine;
pub use hal::{ActiveAudioStream, AudioHal, OpenedAudioStream, default_platform_hal};
pub use mixer::{
    MIN_DBFS, MultiSpeakerMixer, SPEAKING_ACTIVITY_THRESHOLD, SoftPeakLimiter, compute_rms_peak,
    rms_to_dbfs,
};
pub use mock::MockAudioHal;
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub use platform::cpal_hal::CpalAudioHal;
pub use platform::{AudioBackendKind, AudioPlatformInfo, current_platform_audio_info};
pub use ports::{
    AudioEngineHealth, AudioTelemetryListener, AuxiliaryAudioTrack, SpeakerAudioFrame,
    VoiceCaptureSink, VoicePlaybackSource,
};
pub use resample::{CaptureResampler, PlaybackResampler};
pub use ring::{AudioSpscConsumer, AudioSpscProducer, spsc_ring};
pub use stub::StubAudioEngine;
pub use traits::{
    AudioCaptureStatus, AudioDeviceDirection, AudioDeviceInfo, AudioDirection, AudioDspParams,
    AudioEngine, AudioEngineState, AudioError, AudioMeterSnapshot, AudioMixerSnapshot,
    AudioPlaybackStatus, AudioStreamConfig, AudioTransmissionMode, DEFAULT_GAIN, INTERNAL_FRAME_MS,
    INTERNAL_FRAME_SAMPLES_MONO, INTERNAL_SAMPLE_RATE_HZ, MAX_CHANNELS, MAX_GAIN, MAX_HOLD_MS,
    MAX_SAMPLE_RATE_HZ, MAX_VAD_THRESHOLD_DB, MIN_GAIN, MIN_SAMPLE_RATE_HZ, MIN_VAD_THRESHOLD_DB,
    MixerChannelState, MixerParticipantGain, STEREO_10MS_SAMPLES, SampleFormat, clamp_finite_gain,
    validate_channels, validate_device_id, validate_gain, validate_hold_ms, validate_sample_rate,
    validate_vad_threshold_db,
};
