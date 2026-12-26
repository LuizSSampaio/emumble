//! Audio device descriptors, stream configuration, DSP params, and stream status snapshots.

use super::validation::{
    AudioError, DEFAULT_VAD_ATTACK_MS, INTERNAL_FRAME_SAMPLES_MONO, INTERNAL_SAMPLE_RATE_HZ,
    MAX_VAD_ATTACK_MS, validate_channels, validate_device_id, validate_hold_ms,
    validate_sample_rate, validate_vad_attack_ms, validate_vad_threshold_db,
};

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
