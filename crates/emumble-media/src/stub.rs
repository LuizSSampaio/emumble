//! Placeholder media pipeline implementation used until Phase 4 backend wiring lands.

use emumble_core::error::EmumbleError;
use tracing::debug;

use crate::platform::{MediaPlatformInfo, current_platform_media_info};
use crate::traits::{
    CaptureSource, EncoderCapability, LoopbackAudioConfig, LoopbackCaptureProvider,
    LoopbackCaptureStatus, LoopbackSourceInfo, MediaError, MediaPipeline, MediaPipelineState,
    ScreenCaptureProvider, VideoEncoderConfig, validate_non_empty_id,
};

/// Placeholder media pipeline implementation used until Phase 4 backend wiring lands.
#[derive(Debug, Default)]
pub struct StubMediaPipeline;

impl StubMediaPipeline {
    /// Creates a new stub media pipeline.
    pub fn new() -> Self {
        Self
    }
}

impl ScreenCaptureProvider for StubMediaPipeline {
    fn list_sources(&self) -> Result<Vec<CaptureSource>, EmumbleError> {
        debug!("stub media list_sources invoked");
        Ok(Vec::new())
    }

    fn start_capture(&self, source_id: &str) -> Result<(), EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        debug!(source_id, "stub media start_capture invoked");
        Err(MediaError::Unimplemented("start_capture").into())
    }

    fn stop_capture(&self) -> Result<(), EmumbleError> {
        debug!("stub media stop_capture invoked");
        Err(MediaError::Unimplemented("stop_capture").into())
    }
}

impl LoopbackCaptureProvider for StubMediaPipeline {
    fn start_loopback(&self, device_id: Option<&str>) -> Result<(), EmumbleError> {
        if let Some(id) = device_id {
            validate_non_empty_id("device_id", id)?;
        }
        debug!(?device_id, "stub media start_loopback invoked");
        Err(MediaError::Unimplemented("start_loopback").into())
    }

    fn stop_loopback(&self) -> Result<(), EmumbleError> {
        debug!("stub media stop_loopback invoked");
        Err(MediaError::Unimplemented("stop_loopback").into())
    }
}

impl MediaPipeline for StubMediaPipeline {
    fn pipeline_state(&self) -> MediaPipelineState {
        MediaPipelineState::Idle
    }

    fn list_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        debug!("stub media list_loopback_sources invoked");
        Ok(Vec::new())
    }

    fn loopback_status(&self) -> LoopbackCaptureStatus {
        LoopbackCaptureStatus::default()
    }

    fn configure_loopback(&self, config: LoopbackAudioConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        debug!(?config, "stub media configure_loopback invoked");
        Err(MediaError::Unimplemented("configure_loopback").into())
    }

    fn encoder_capabilities(&self) -> Vec<EncoderCapability> {
        Vec::new()
    }

    fn configure_encoder(&self, config: VideoEncoderConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        debug!(?config, "stub media configure_encoder invoked");
        Err(MediaError::Unimplemented("configure_encoder").into())
    }

    fn request_keyframe(&self) -> Result<(), EmumbleError> {
        debug!("stub media request_keyframe invoked");
        Err(MediaError::Unimplemented("request_keyframe").into())
    }

    fn platform_info(&self) -> MediaPlatformInfo {
        current_platform_media_info()
    }
}
