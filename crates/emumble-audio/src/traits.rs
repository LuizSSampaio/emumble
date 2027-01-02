//! Audio device DTOs, stream/DSP validation, mixer snapshots, and service trait contracts.

use emumble_core::config::{DEFAULT_VAD_ATTACK_MS, MAX_VAD_ATTACK_MS};
use emumble_core::error::EmumbleError;
use emumble_core::ids::UserKey;
use thiserror::Error;

use crate::platform::AudioPlatformInfo;

/// Minimum supported linear gain multiplier (muted).
pub const MIN_GAIN: f32 = 0.0;
/// Maximum supported linear gain multiplier (200% boost).
pub const MAX_GAIN: f32 = 2.0;
/// Default unity linear gain multiplier (100%).
pub const DEFAULT_GAIN: f32 = 1.0;

/// Internal mixing and DSP pipeline sample rate in Hz.
pub const INTERNAL_SAMPLE_RATE_HZ: u32 = 48_000;
/// Internal mixing and DSP frame duration in milliseconds.
pub const INTERNAL_FRAME_MS: u32 = 10;
/// Internal mono frame size in samples (`48_000 Hz * 10 ms`).
pub const INTERNAL_FRAME_SAMPLES_MONO: usize = 480;
/// Number of interleaved samples in a 10 ms 48 kHz stereo frame (`480 * 2`).
pub const STEREO_10MS_SAMPLES: usize = INTERNAL_FRAME_SAMPLES_MONO * 2;

/// Minimum accepted stream sample rate in Hz.
pub const MIN_SAMPLE_RATE_HZ: u32 = 8_000;
/// Maximum accepted stream sample rate in Hz.
pub const MAX_SAMPLE_RATE_HZ: u32 = 192_000;
/// Maximum accepted interleaved channel count.
pub const MAX_CHANNELS: u16 = 32;

/// Minimum accepted VAD activation threshold in dBFS.
pub const MIN_VAD_THRESHOLD_DB: f32 = -96.0;
/// Maximum accepted VAD activation threshold in dBFS.
pub const MAX_VAD_THRESHOLD_DB: f32 = 0.0;
/// Maximum accepted PTT release tail or VAD hold duration in milliseconds.
pub const MAX_HOLD_MS: u32 = 5_000;

/// Errors produced by the audio domain crate.
#[derive(Debug, Error)]
pub enum AudioError {
    #[error("audio engine operation is not yet implemented: {0}")]
    Unimplemented(&'static str),

    #[error("invalid audio parameter: {0}")]
    InvalidParameter(String),

    #[error("audio device not found: {0}")]
    DeviceNotFound(String),

    #[error("audio backend unavailable: {0}")]
    BackendUnavailable(String),

    #[error("invalid audio engine state: {0}")]
    InvalidState(String),
}

impl From<AudioError> for EmumbleError {
    fn from(err: AudioError) -> Self {
        Self::Audio(err.to_string())
    }
}

/// Validates that a linear gain value is finite and within `0.0..=2.0`, normalizing `-0.0` to `+0.0`.
pub fn validate_gain(gain: f32) -> Result<f32, AudioError> {
    emumble_core::validate_gain("gain", gain, MIN_GAIN, MAX_GAIN)
        .map_err(|err| AudioError::InvalidParameter(err.to_string()))
}

/// Clamps a finite linear gain value into `0.0..=2.0`, rejecting `NaN` and infinities.
pub fn clamp_finite_gain(gain: f32) -> Result<f32, AudioError> {
    if !gain.is_finite() {
        return Err(AudioError::InvalidParameter(format!(
            "gain {gain} must be finite"
        )));
    }
    let clamped = gain.clamp(MIN_GAIN, MAX_GAIN);
    Ok(if clamped == 0.0 { 0.0 } else { clamped })
}

/// Validates that a sample rate falls within `8_000..=192_000` Hz.
pub fn validate_sample_rate(rate_hz: u32) -> Result<u32, AudioError> {
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&rate_hz) {
        return Err(AudioError::InvalidParameter(format!(
            "sample rate {rate_hz} Hz must be within {MIN_SAMPLE_RATE_HZ}..={MAX_SAMPLE_RATE_HZ}"
        )));
    }
    Ok(rate_hz)
}

/// Validates that a channel count falls within `1..=32`.
pub fn validate_channels(channels: u16) -> Result<u16, AudioError> {
    if channels == 0 || channels > MAX_CHANNELS {
        return Err(AudioError::InvalidParameter(format!(
            "channel count {channels} must be within 1..={MAX_CHANNELS}"
        )));
    }
    Ok(channels)
}

/// Validates that a device identifier is non-empty after trimming and free of control characters.
pub fn validate_device_id(id: &str) -> Result<(), AudioError> {
    emumble_core::validate_non_empty_id("device id", id)
        .map(|_| ())
        .map_err(|err| AudioError::InvalidParameter(err.to_string()))
}

/// Validates that a VAD threshold is finite and within `-96.0..=0.0` dBFS.
pub fn validate_vad_threshold_db(db: f32) -> Result<f32, AudioError> {
    if !db.is_finite() || !(MIN_VAD_THRESHOLD_DB..=MAX_VAD_THRESHOLD_DB).contains(&db) {
        return Err(AudioError::InvalidParameter(format!(
            "vad threshold {db} dB must be finite and within {MIN_VAD_THRESHOLD_DB}..={MAX_VAD_THRESHOLD_DB}"
        )));
    }
    Ok(if db == 0.0 { 0.0 } else { db })
}

/// Validates that a hold or release-tail duration is at most `5_000` ms.
pub fn validate_hold_ms(ms: u32) -> Result<u32, AudioError> {
    if ms > MAX_HOLD_MS {
        return Err(AudioError::InvalidParameter(format!(
            "hold duration {ms} ms must be <= {MAX_HOLD_MS} ms"
        )));
    }
    Ok(ms)
}

/// Validates that a VAD attack/grace duration is at most `500` ms.
pub fn validate_vad_attack_ms(ms: u32) -> Result<u32, AudioError> {
    if ms > MAX_VAD_ATTACK_MS {
        return Err(AudioError::InvalidParameter(format!(
            "vad attack duration {ms} ms must be <= {MAX_VAD_ATTACK_MS} ms"
        )));
    }
    Ok(ms)
}

/// Audio device direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioDeviceDirection {
    Input,
    Output,
}

/// Backwards-compatible alias matching the Phase 1 M1 API.
pub type AudioDirection = AudioDeviceDirection;

/// Metadata describing an enumerated audio input or output device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub direction: AudioDeviceDirection,
    pub is_default: bool,
    pub sample_rate_hz: u32,
    pub channels: u16,
}

/// PCM sample representation for an audio stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SampleFormat {
    #[default]
    F32,
    I16,
    I32,
}

impl SampleFormat {
    /// Returns the number of bytes per single channel sample.
    pub const fn bytes_per_sample(self) -> usize {
        match self {
            Self::F32 | Self::I32 => 4,
            Self::I16 => 2,
        }
    }
}

/// Configuration used when opening a capture or playback stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioStreamConfig {
    pub device_id: Option<String>,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub buffer_frames: u32,
    pub sample_format: SampleFormat,
}

impl AudioStreamConfig {
    /// Returns the default mono 48 kHz / 10 ms capture stream configuration.
    pub fn default_capture() -> Self {
        Self {
            device_id: None,
            sample_rate_hz: INTERNAL_SAMPLE_RATE_HZ,
            channels: 1,
            buffer_frames: INTERNAL_FRAME_SAMPLES_MONO as u32,
            sample_format: SampleFormat::F32,
        }
    }

    /// Returns the default stereo 48 kHz / 10 ms playback stream configuration.
    pub fn default_playback() -> Self {
        Self {
            device_id: None,
            sample_rate_hz: INTERNAL_SAMPLE_RATE_HZ,
            channels: 2,
            buffer_frames: INTERNAL_FRAME_SAMPLES_MONO as u32,
            sample_format: SampleFormat::F32,
        }
    }

    /// Validates all fields of the stream configuration.
    pub fn validate(&self) -> Result<(), AudioError> {
        if let Some(device_id) = &self.device_id {
            validate_device_id(device_id)?;
        }
        validate_sample_rate(self.sample_rate_hz)?;
        validate_channels(self.channels)?;
        if self.buffer_frames == 0 {
            return Err(AudioError::InvalidParameter(
                "buffer_frames must be > 0".to_owned(),
            ));
        }
        let _ = self.total_samples_per_buffer()?;
        Ok(())
    }

    /// Returns the nominal buffer duration in milliseconds if `sample_rate_hz > 0`.
    pub fn frame_duration_ms(&self) -> Option<f32> {
        (self.sample_rate_hz > 0)
            .then_some((self.buffer_frames as f32 * 1000.0) / self.sample_rate_hz as f32)
    }

    /// Computes total interleaved samples per buffer using overflow-safe arithmetic.
    pub fn total_samples_per_buffer(&self) -> Result<usize, AudioError> {
        let total = self
            .buffer_frames
            .checked_mul(u32::from(self.channels))
            .ok_or_else(|| {
                AudioError::InvalidParameter("audio buffer sample count overflows u32".to_owned())
            })?;
        usize::try_from(total).map_err(|_| {
            AudioError::InvalidParameter("audio buffer sample count overflows usize".to_owned())
        })
    }
}

/// Lifecycle state of the audio engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AudioEngineState {
    #[default]
    Stopped,
    Starting,
    Running,
    Degraded,
    Stopping,
}

/// Voice transmission gating mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AudioTransmissionMode {
    #[default]
    PushToTalk,
    VoiceActivity,
    Continuous,
}

/// Real-time voice DSP and transmission gating parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioDspParams {
    pub aec_enabled: bool,
    pub noise_suppression_enabled: bool,
    pub agc_enabled: bool,
    pub transmission_mode: AudioTransmissionMode,
    pub vad_threshold_db: f32,
    pub vad_attack_ms: u32,
    pub vad_hold_ms: u32,
    pub ptt_release_delay_ms: u32,
}

impl Default for AudioDspParams {
    fn default() -> Self {
        Self {
            aec_enabled: true,
            noise_suppression_enabled: true,
            agc_enabled: true,
            transmission_mode: AudioTransmissionMode::PushToTalk,
            vad_threshold_db: -40.0,
            vad_attack_ms: DEFAULT_VAD_ATTACK_MS,
            vad_hold_ms: 250,
            ptt_release_delay_ms: 150,
        }
    }
}

impl AudioDspParams {
    /// Default VAD attack/grace duration in milliseconds.
    pub const DEFAULT_VAD_ATTACK_MS: u32 = DEFAULT_VAD_ATTACK_MS;
    /// Maximum accepted VAD attack/grace duration in milliseconds.
    pub const MAX_VAD_ATTACK_MS: u32 = MAX_VAD_ATTACK_MS;

    /// Validates a VAD attack/grace duration in milliseconds (`<= 500` ms).
    pub fn validate_vad_attack_ms(ms: u32) -> Result<u32, AudioError> {
        validate_vad_attack_ms(ms)
    }

    /// Validates threshold and hold/release timing parameters.
    pub fn validate(&self) -> Result<(), AudioError> {
        validate_vad_threshold_db(self.vad_threshold_db)?;
        validate_vad_attack_ms(self.vad_attack_ms)?;
        validate_hold_ms(self.vad_hold_ms)?;
        validate_hold_ms(self.ptt_release_delay_ms)?;
        Ok(())
    }
}

/// Snapshot of active voice capture state and counters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioCaptureStatus {
    pub active: bool,
    pub device_id: Option<String>,
    pub config: AudioStreamConfig,
    pub ptt_active: bool,
    pub vad_open: bool,
    pub transmitting: bool,
    pub underrun_count: u64,
    pub overrun_count: u64,
}

impl Default for AudioCaptureStatus {
    fn default() -> Self {
        Self {
            active: false,
            device_id: None,
            config: AudioStreamConfig::default_capture(),
            ptt_active: false,
            vad_open: false,
            transmitting: false,
            underrun_count: 0,
            overrun_count: 0,
        }
    }
}

/// Snapshot of active playback state and counters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioPlaybackStatus {
    pub active: bool,
    pub device_id: Option<String>,
    pub config: AudioStreamConfig,
    pub underrun_count: u64,
    pub limiter_engaged: bool,
}

impl Default for AudioPlaybackStatus {
    fn default() -> Self {
        Self {
            active: false,
            device_id: None,
            config: AudioStreamConfig::default_playback(),
            underrun_count: 0,
            limiter_engaged: false,
        }
    }
}

/// Desired local mixer gain and mute override for a single participant.
#[derive(Debug, Clone, PartialEq)]
pub struct MixerParticipantGain {
    pub user: UserKey,
    pub gain: f32,
    pub muted: bool,
}

impl MixerParticipantGain {
    /// Constructs a validated participant mixer setting, normalizing `-0.0` gain to `+0.0`.
    pub fn new(user: UserKey, gain: f32, muted: bool) -> Result<Self, AudioError> {
        let gain = validate_gain(gain)?;
        Ok(Self { user, gain, muted })
    }

    /// Validates that `gain` is finite and within `0.0..=2.0`.
    pub fn validate(&self) -> Result<(), AudioError> {
        let _ = validate_gain(self.gain)?;
        Ok(())
    }
}

/// Read-only per-participant mixer channel telemetry.
#[derive(Debug, Clone, PartialEq)]
pub struct MixerChannelState {
    pub user: UserKey,
    pub gain: f32,
    pub muted: bool,
    pub speaking: bool,
    pub rms: f32,
    pub peak: f32,
}

/// Snapshot of the multi-speaker output mixer state.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioMixerSnapshot {
    pub master_gain: f32,
    pub self_muted: bool,
    pub self_deafened: bool,
    pub limiter_engaged: bool,
    pub channels: Vec<MixerChannelState>,
}

impl Default for AudioMixerSnapshot {
    fn default() -> Self {
        Self {
            master_gain: DEFAULT_GAIN,
            self_muted: false,
            self_deafened: false,
            limiter_engaged: false,
            channels: Vec::new(),
        }
    }
}

/// Real-time input/output level meter snapshot for UI display.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AudioMeterSnapshot {
    pub input_rms: f32,
    pub input_peak: f32,
    pub output_rms: f32,
    pub output_peak: f32,
    pub transmitting: bool,
}

/// Dyn-compatible boundary for cross-platform audio I/O, mixing, DSP, and metering.
pub trait AudioEngine: Send + Sync {
    /// Lists available audio devices for the requested direction.
    fn list_devices(&self, direction: AudioDirection)
    -> Result<Vec<AudioDeviceInfo>, EmumbleError>;

    /// Returns the latest input/output RMS and peak level snapshot.
    fn meter_snapshot(&self) -> AudioMeterSnapshot;

    /// Updates local self-mute state.
    fn set_self_muted(&self, muted: bool) -> Result<(), EmumbleError>;

    /// Updates local self-deafen state.
    fn set_self_deafened(&self, deafened: bool) -> Result<(), EmumbleError>;

    /// Returns the current lifecycle state of the engine.
    fn engine_state(&self) -> AudioEngineState;

    /// Returns the current capture stream status snapshot.
    fn capture_status(&self) -> AudioCaptureStatus;

    /// Returns the current playback stream status snapshot.
    fn playback_status(&self) -> AudioPlaybackStatus;

    /// Returns the latest multi-speaker mixer snapshot.
    fn mixer_snapshot(&self) -> AudioMixerSnapshot;

    /// Sets the master output gain multiplier within `0.0..=2.0`.
    fn set_master_gain(&self, gain: f32) -> Result<(), EmumbleError>;

    /// Sets a participant's local mixer gain multiplier within `0.0..=2.0`.
    fn set_participant_gain(&self, user: &UserKey, gain: f32) -> Result<(), EmumbleError>;

    /// Sets a participant's local mute state.
    fn set_participant_muted(&self, user: &UserKey, muted: bool) -> Result<(), EmumbleError>;

    /// Updates the push-to-talk key hold state.
    fn set_ptt_active(&self, active: bool) -> Result<(), EmumbleError>;

    /// Applies updated voice DSP and transmission gating parameters.
    fn configure_dsp(&self, params: AudioDspParams) -> Result<(), EmumbleError>;

    /// Starts microphone capture using the supplied stream configuration.
    fn start_capture(&self, config: AudioStreamConfig) -> Result<(), EmumbleError>;

    /// Stops any active microphone capture stream.
    fn stop_capture(&self) -> Result<(), EmumbleError>;

    /// Starts audio playback using the supplied stream configuration.
    fn start_playback(&self, config: AudioStreamConfig) -> Result<(), EmumbleError>;

    /// Stops any active audio playback stream.
    fn stop_playback(&self) -> Result<(), EmumbleError>;

    /// Returns metadata describing the active platform audio backend.
    fn backend_info(&self) -> AudioPlatformInfo;
}
