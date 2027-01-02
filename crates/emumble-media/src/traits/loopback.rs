//! Desktop/system audio loopback DTOs, configuration validation, and capture traits.

use std::sync::Arc;

use emumble_core::error::EmumbleError;

use super::{
    LOOPBACK_CHANNELS, LOOPBACK_FRAME_MS, LOOPBACK_SAMPLE_RATE_HZ, LoopbackCaptureProvider,
    MAX_LOOPBACK_CHANNELS, MAX_LOOPBACK_FRAME_MS, MAX_LOOPBACK_SAMPLE_RATE_HZ,
    MIN_LOOPBACK_FRAME_MS, MIN_LOOPBACK_SAMPLE_RATE_HZ, MediaError, validate_loopback_gain,
    validate_non_empty_id,
};

/// Validates loopback sample rate, channel count, and frame duration bounds.
pub(crate) fn validate_loopback_params(
    sample_rate_hz: u32,
    channels: u16,
    frame_duration_ms: u32,
) -> Result<(), MediaError> {
    if !(MIN_LOOPBACK_SAMPLE_RATE_HZ..=MAX_LOOPBACK_SAMPLE_RATE_HZ).contains(&sample_rate_hz) {
        return Err(MediaError::InvalidParameter(format!(
            "loopback sample_rate_hz {sample_rate_hz} must be within {MIN_LOOPBACK_SAMPLE_RATE_HZ}..={MAX_LOOPBACK_SAMPLE_RATE_HZ}"
        )));
    }
    if channels == 0 || channels > MAX_LOOPBACK_CHANNELS {
        return Err(MediaError::InvalidParameter(format!(
            "loopback channels {channels} must be within 1..={MAX_LOOPBACK_CHANNELS}"
        )));
    }
    if !(MIN_LOOPBACK_FRAME_MS..=MAX_LOOPBACK_FRAME_MS).contains(&frame_duration_ms) {
        return Err(MediaError::InvalidParameter(format!(
            "loopback frame_duration_ms {frame_duration_ms} must be within {MIN_LOOPBACK_FRAME_MS}..={MAX_LOOPBACK_FRAME_MS}"
        )));
    }
    Ok(())
}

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
        validate_loopback_params(self.sample_rate_hz, self.channels, self.frame_duration_ms)?;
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

/// Resampled 48 kHz interleaved `f32` audio frame produced by the loopback engine.
#[derive(Debug, Clone, PartialEq)]
pub struct LoopbackAudioFrame {
    pub samples_interleaved: Arc<[f32]>,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub pts_us: u64,
    pub is_silence: bool,
}

/// Callback sink receiving continuous 48 kHz stereo interleaved `f32` loopback frames.
pub trait LoopbackPcmSink: Send + Sync {
    /// Handles a 48 kHz stereo interleaved PCM frame (`is_silence` indicates padded silence).
    fn on_loopback_pcm(&self, interleaved_48khz_stereo: &[f32], pts_us: u64, is_silence: bool);
}

/// Unified dyn-compatible system/desktop audio loopback control and 48 kHz stereo pull surface.
pub trait SystemAudioCapture: LoopbackCaptureProvider + Send + Sync {
    /// Applies updated loopback capture settings (takes effect immediately when running).
    fn configure_loopback(&self, config: LoopbackAudioConfig) -> Result<(), EmumbleError>;

    /// Enumerates available desktop/system audio loopback or monitor sources.
    fn list_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError>;

    /// Returns the latest system audio loopback capture status snapshot.
    fn loopback_status(&self) -> LoopbackCaptureStatus;

    /// Updates linear gain (`0.0..=2.0`) dynamically without restarting capture.
    fn set_gain(&self, gain: f32) -> Result<(), EmumbleError>;

    /// Updates mute state dynamically without stopping silence/PCM cadence.
    fn set_muted(&self, muted: bool);

    /// Pulls interleaved 48 kHz stereo `f32` samples into `out`, returning samples written.
    fn pull_48khz_stereo(&self, out: &mut [f32]) -> usize;

    /// Registers or clears the push PCM sink notified on each processed loopback frame.
    fn set_pcm_sink(&self, sink: Option<Arc<dyn LoopbackPcmSink>>);
}
