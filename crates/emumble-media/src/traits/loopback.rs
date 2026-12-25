//! Desktop/system audio loopback DTOs and configuration validation.

use super::error::{
    LOOPBACK_CHANNELS, LOOPBACK_FRAME_MS, LOOPBACK_SAMPLE_RATE_HZ, MAX_LOOPBACK_CHANNELS,
    MAX_LOOPBACK_FRAME_MS, MAX_LOOPBACK_SAMPLE_RATE_HZ, MIN_LOOPBACK_FRAME_MS,
    MIN_LOOPBACK_SAMPLE_RATE_HZ, MediaError, validate_loopback_gain, validate_non_empty_id,
};

/// Sample format for captured desktop/system loopback audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LoopbackSampleFormat {
    #[default]
    F32,
    I16,
}

/// Metadata describing a desktop/system audio loopback or monitor source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopbackSourceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub is_monitor: bool,
}

/// Configuration for continuous desktop/system audio loopback capture.
#[derive(Debug, Clone, PartialEq)]
pub struct LoopbackAudioConfig {
    pub device_id: Option<String>,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub sample_format: LoopbackSampleFormat,
    pub frame_duration_ms: u32,
    pub silence_padding: bool,
    pub exclude_self_output: bool,
    pub gain: f32,
    pub muted: bool,
}

impl Default for LoopbackAudioConfig {
    fn default() -> Self {
        Self {
            device_id: None,
            sample_rate_hz: LOOPBACK_SAMPLE_RATE_HZ,
            channels: LOOPBACK_CHANNELS,
            sample_format: LoopbackSampleFormat::F32,
            frame_duration_ms: LOOPBACK_FRAME_MS,
            silence_padding: true,
            exclude_self_output: true,
            gain: 1.0,
            muted: false,
        }
    }
}

impl LoopbackAudioConfig {
    /// Validates loopback device id, sample rate, channel count, frame duration, and gain.
    pub fn validate(&self) -> Result<(), MediaError> {
        if let Some(device_id) = &self.device_id {
            validate_non_empty_id("device_id", device_id)?;
        }
        if !(MIN_LOOPBACK_SAMPLE_RATE_HZ..=MAX_LOOPBACK_SAMPLE_RATE_HZ)
            .contains(&self.sample_rate_hz)
        {
            return Err(MediaError::InvalidParameter(format!(
                "loopback sample_rate_hz {} must be within {MIN_LOOPBACK_SAMPLE_RATE_HZ}..={MAX_LOOPBACK_SAMPLE_RATE_HZ}",
                self.sample_rate_hz
            )));
        }
        if self.channels == 0 || self.channels > MAX_LOOPBACK_CHANNELS {
            return Err(MediaError::InvalidParameter(format!(
                "loopback channels {} must be within 1..={MAX_LOOPBACK_CHANNELS}",
                self.channels
            )));
        }
        if !(MIN_LOOPBACK_FRAME_MS..=MAX_LOOPBACK_FRAME_MS).contains(&self.frame_duration_ms) {
            return Err(MediaError::InvalidParameter(format!(
                "loopback frame_duration_ms {} must be within {MIN_LOOPBACK_FRAME_MS}..={MAX_LOOPBACK_FRAME_MS}",
                self.frame_duration_ms
            )));
        }
        let _ = validate_loopback_gain(self.gain)?;
        Ok(())
    }
}

/// Snapshot of system audio loopback capture activity and counters.
#[derive(Debug, Clone, PartialEq)]
pub struct LoopbackCaptureStatus {
    pub active: bool,
    pub device_id: Option<String>,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub silence_frames_emitted: u64,
    pub captured_frames: u64,
    pub muted: bool,
    pub gain: f32,
}

impl Default for LoopbackCaptureStatus {
    fn default() -> Self {
        Self {
            active: false,
            device_id: None,
            sample_rate_hz: LOOPBACK_SAMPLE_RATE_HZ,
            channels: LOOPBACK_CHANNELS,
            silence_frames_emitted: 0,
            captured_frames: 0,
            muted: false,
            gain: 1.0,
        }
    }
}
