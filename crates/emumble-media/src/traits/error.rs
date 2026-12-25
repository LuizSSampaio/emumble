//! Media parameter constants, error types, and shared validation helpers.

use emumble_core::error::EmumbleError;
use thiserror::Error;

/// Default loopback audio sample rate in Hz.
pub const LOOPBACK_SAMPLE_RATE_HZ: u32 = 48_000;
/// Default loopback audio channel count (stereo).
pub const LOOPBACK_CHANNELS: u16 = 2;
/// Default loopback audio frame duration in milliseconds.
pub const LOOPBACK_FRAME_MS: u32 = 10;
/// Default loopback audio frame size per channel (`48_000 Hz * 10 ms`).
pub const LOOPBACK_FRAME_SAMPLES_PER_CHANNEL: usize = 480;

/// Minimum accepted loopback audio sample rate in Hz.
pub const MIN_LOOPBACK_SAMPLE_RATE_HZ: u32 = 8_000;
/// Maximum accepted loopback audio sample rate in Hz.
pub const MAX_LOOPBACK_SAMPLE_RATE_HZ: u32 = 192_000;
/// Maximum accepted loopback audio channel count.
pub const MAX_LOOPBACK_CHANNELS: u16 = 8;
/// Minimum accepted loopback frame duration in milliseconds.
pub const MIN_LOOPBACK_FRAME_MS: u32 = 5;
/// Maximum accepted loopback frame duration in milliseconds.
pub const MAX_LOOPBACK_FRAME_MS: u32 = 100;

/// Maximum accepted video frame width or height in pixels.
pub const MAX_VIDEO_DIMENSION: u32 = 16_384;
/// Maximum accepted video frame rate in frames per second.
pub const MAX_FPS: u32 = 240;
/// Minimum accepted target video bitrate in kbps.
pub const MIN_BITRATE_KBPS: u32 = 100;
/// Maximum accepted target video bitrate in kbps.
pub const MAX_BITRATE_KBPS: u32 = 50_000;
/// Default keyframe interval in seconds for WebRTC screen sharing.
pub const DEFAULT_KEYFRAME_INTERVAL_SECS: u32 = 2;
/// Maximum accepted keyframe interval in seconds.
pub const MAX_KEYFRAME_INTERVAL_SECS: u32 = 60;

/// Minimum supported loopback audio gain multiplier.
pub const MIN_LOOPBACK_GAIN: f32 = 0.0;
/// Maximum supported loopback audio gain multiplier.
pub const MAX_LOOPBACK_GAIN: f32 = 2.0;

/// Errors produced by the media capture and codec domain crate.
#[derive(Debug, Error)]
pub enum MediaError {
    #[error("media pipeline operation is not yet implemented: {0}")]
    Unimplemented(&'static str),

    #[error("invalid media parameter: {0}")]
    InvalidParameter(String),

    #[error("invalid video frame descriptor: {0}")]
    InvalidFrame(String),

    #[error("capture source not found: {0}")]
    SourceNotFound(String),

    #[error("video encoder unavailable: {0}")]
    EncoderUnavailable(String),

    #[error("media backend unavailable: {0}")]
    BackendUnavailable(String),

    #[error("invalid media pipeline state: {0}")]
    InvalidState(String),
}

impl From<MediaError> for EmumbleError {
    fn from(err: MediaError) -> Self {
        Self::Media(err.to_string())
    }
}

/// Rounds a pixel dimension down to the nearest even integer.
pub const fn round_down_even(dim: u32) -> u32 {
    dim & !1
}

/// Validates that an identifier is non-empty after trimming and free of control characters.
pub fn validate_non_empty_id(field: &'static str, id: &str) -> Result<(), MediaError> {
    if id.trim().is_empty() || id.chars().any(char::is_control) {
        return Err(MediaError::InvalidParameter(format!(
            "{field} must be non-empty and free of control characters"
        )));
    }
    Ok(())
}

/// Validates that a loopback linear gain value is finite and within `0.0..=2.0`.
///
/// Normalizes `-0.0` to `+0.0`.
pub fn validate_loopback_gain(gain: f32) -> Result<f32, MediaError> {
    if !gain.is_finite() || !(MIN_LOOPBACK_GAIN..=MAX_LOOPBACK_GAIN).contains(&gain) {
        return Err(MediaError::InvalidParameter(format!(
            "loopback gain {gain} must be finite and within {MIN_LOOPBACK_GAIN}..={MAX_LOOPBACK_GAIN}"
        )));
    }
    Ok(if gain == 0.0 { 0.0 } else { gain })
}
