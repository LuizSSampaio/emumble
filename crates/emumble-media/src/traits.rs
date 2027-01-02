//! Screen/window capture, system audio loopback, video frame, and codec DTOs and traits.

mod capture;
mod codec;
mod loopback;

use emumble_core::error::EmumbleError;
use thiserror::Error;
use tokio::sync::mpsc;

pub use capture::{
    CaptureSource, CaptureSourceInfo, CaptureSourceKind, CapturedVideoFrame, PixelFormat,
    ScreenCaptureConfig, ThumbnailPreview, VideoFrameDescriptor, VideoFrameMeta, VideoFrameSink,
};
pub use codec::{
    DecodedVideoFrame, EncodedVideoPacket, EncoderCapability, ResolvedVideoPreset, VideoCodecKind,
    VideoDecoder, VideoDecoderBackend, VideoEncoder, VideoEncoderBackend, VideoEncoderConfig,
    VideoEncoderPreset,
};
pub(crate) use loopback::validate_loopback_params;
pub use loopback::{
    LoopbackAudioConfig, LoopbackAudioFrame, LoopbackCaptureStatus, LoopbackPcmSink,
    LoopbackSampleFormat, LoopbackSourceInfo, SystemAudioCapture,
};

use crate::platform::MediaPlatformInfo;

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
    emumble_core::validate_non_empty_id(field, id)
        .map(|_| ())
        .map_err(|_| {
            MediaError::InvalidParameter(format!(
                "{field} must be non-empty and free of control characters"
            ))
        })
}

/// Validates that a loopback linear gain value is finite and within `0.0..=2.0`.
///
/// Normalizes `-0.0` to `+0.0`.
pub fn validate_loopback_gain(gain: f32) -> Result<f32, MediaError> {
    emumble_core::validate_gain("loopback gain", gain, MIN_LOOPBACK_GAIN, MAX_LOOPBACK_GAIN)
        .map_err(|_| {
        MediaError::InvalidParameter(format!(
            "loopback gain {gain} must be finite and within {MIN_LOOPBACK_GAIN}..={MAX_LOOPBACK_GAIN}"
        ))
    })
}

/// Lifecycle state of the media capture/encoding pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MediaPipelineState {
    #[default]
    Idle,
    Capturing,
    Encoding,
    Stopping,
    Error,
}

/// Boundary for cross-platform monitor and window capture.
pub trait ScreenCaptureProvider: Send + Sync {
    /// Enumerates capturable monitors and windows.
    fn list_sources(&self) -> Result<Vec<CaptureSource>, EmumbleError>;

    /// Begins capturing frames for the given source identifier.
    fn start_capture(&self, source_id: &str) -> Result<(), EmumbleError>;

    /// Stops any active capture session.
    fn stop_capture(&self) -> Result<(), EmumbleError>;
}

/// Boundary for cross-platform system/desktop audio loopback capture.
pub trait LoopbackCaptureProvider: Send + Sync {
    /// Begins capturing desktop audio from the specified output/monitor device or default output.
    fn start_loopback(&self, device_id: Option<&str>) -> Result<(), EmumbleError>;

    /// Stops any active system audio loopback capture.
    fn stop_loopback(&self) -> Result<(), EmumbleError>;
}

/// Combined dyn-compatible media pipeline spanning screen capture, loopback audio, and encoding.
pub trait MediaPipeline: ScreenCaptureProvider + LoopbackCaptureProvider + Send + Sync {
    /// Returns the current pipeline lifecycle state.
    fn pipeline_state(&self) -> MediaPipelineState;

    /// Enumerates available desktop/system audio loopback or monitor sources.
    fn list_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError>;

    /// Returns the latest system audio loopback capture status snapshot.
    fn loopback_status(&self) -> LoopbackCaptureStatus;

    /// Applies updated loopback audio capture configuration.
    fn configure_loopback(&self, config: LoopbackAudioConfig) -> Result<(), EmumbleError>;

    /// Returns probed video encoder capabilities (empty until FFmpeg probing lands).
    fn encoder_capabilities(&self) -> Vec<EncoderCapability>;

    /// Configures the active video encoder parameters.
    fn configure_encoder(&self, config: VideoEncoderConfig) -> Result<(), EmumbleError>;

    /// Requests an immediate intra/keyframe (e.g. in response to PLI/FIR).
    fn request_keyframe(&self) -> Result<(), EmumbleError>;

    /// Returns static metadata describing the active platform media backend seam.
    fn platform_info(&self) -> MediaPlatformInfo;

    /// Returns `true` when the active capture backend provides a native OS display selector.
    fn has_native_display_selector(&self) -> bool {
        self.platform_info()
            .display_server
            .has_native_display_selector()
    }

    /// Grabs a single `RGBA8` thumbnail preview for `source_id` without starting streaming.
    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        Err(MediaError::Unimplemented("grab_thumbnail").into())
    }

    /// Subscribes to a bounded stream of captured video frames when supported by the pipeline.
    fn subscribe_frames(&self) -> Option<mpsc::Receiver<CapturedVideoFrame>> {
        None
    }
}
