//! Fallback media backend seam for platforms other than Linux and Windows.

use emumble_core::error::EmumbleError;

use crate::traits::{
    CaptureSourceInfo, LoopbackAudioConfig, LoopbackSourceInfo, MediaError, ScreenCaptureConfig,
};

use super::{
    DisplayServerKind, LoopbackBackendKind, LoopbackCaptureBackend, MediaPlatformInfo,
    ScreenCaptureBackend, ScreenCaptureBackendKind,
};

/// Screen capture backend returning [`MediaError::BackendUnavailable`] on unsupported targets.
#[derive(Debug, Default)]
pub struct UnsupportedScreenCaptureBackend;

impl ScreenCaptureBackend for UnsupportedScreenCaptureBackend {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        ScreenCaptureBackendKind::Unsupported
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
    }

    fn begin_capture(&self, config: &ScreenCaptureConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
    }

    fn end_capture(&self) -> Result<(), EmumbleError> {
        Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
    }
}

/// Loopback backend returning [`MediaError::BackendUnavailable`] on unsupported targets.
#[derive(Debug, Default)]
pub struct UnsupportedLoopbackBackend;

impl LoopbackCaptureBackend for UnsupportedLoopbackBackend {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::Unsupported
    }

    fn enumerate_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
    }

    fn begin_loopback(&self, config: &LoopbackAudioConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
    }

    fn end_loopback(&self) -> Result<(), EmumbleError> {
        Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
    }
}

/// Returns static metadata for unsupported operating systems.
pub fn platform_media_info() -> MediaPlatformInfo {
    MediaPlatformInfo {
        os: std::env::consts::OS,
        display_server: DisplayServerKind::Unknown,
        screen_capture_backends: &[ScreenCaptureBackendKind::Unsupported],
        loopback_backends: &[LoopbackBackendKind::Unsupported],
        encoder_priority: &[],
        decoder_priority: &[],
    }
}
