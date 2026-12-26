//! Audio parameter constants, error types, and validation helpers.

use emumble_core::error::EmumbleError;
use thiserror::Error;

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
/// Default VAD attack/grace duration in milliseconds.
pub const DEFAULT_VAD_ATTACK_MS: u32 = 20;
/// Maximum accepted VAD attack/grace duration in milliseconds.
pub const MAX_VAD_ATTACK_MS: u32 = 500;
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

/// Validates that a linear gain value is finite and within `0.0..=2.0`.
///
/// Normalizes `-0.0` to `+0.0`.
pub fn validate_gain(gain: f32) -> Result<f32, AudioError> {
    if !gain.is_finite() || !(MIN_GAIN..=MAX_GAIN).contains(&gain) {
        return Err(AudioError::InvalidParameter(format!(
            "gain {gain} must be finite and within {MIN_GAIN}..={MAX_GAIN}"
        )));
    }
    Ok(if gain == 0.0 { 0.0 } else { gain })
}

/// Clamps a finite linear gain value into `0.0..=2.0`, rejecting `NaN` and infinities.
///
/// Normalizes `-0.0` to `+0.0`.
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
    if id.trim().is_empty() || id.chars().any(char::is_control) {
        return Err(AudioError::InvalidParameter(
            "device id must be non-empty and free of control characters".to_owned(),
        ));
    }
    Ok(())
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
