//! Screen capture, loopback capture, and combined media pipeline trait boundaries.

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use super::capture::{CaptureSource, CapturedVideoFrame, ThumbnailPreview};
use super::codec::EncoderCapability;
use super::encoder_config::VideoEncoderConfig;
use super::error::{MediaError, validate_non_empty_id};
use super::loopback::{LoopbackAudioConfig, LoopbackCaptureStatus, LoopbackSourceInfo};
use crate::platform::MediaPlatformInfo;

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
