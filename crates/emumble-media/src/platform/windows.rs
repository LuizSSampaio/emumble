//! Windows media capture and loopback seam (DXGI Desktop Duplication, WGC, WASAPI loopback).

mod backends;
pub mod dxgi;
pub mod wasapi_loopback;
pub mod wgc;

pub use backends::{
    WindowsAutoScreenCaptureHal, WindowsLoopbackBackend, WindowsScreenCaptureBackend,
    default_loopback_hal, default_screen_capture_hal,
};

use crate::traits::{
    MAX_LOOPBACK_FRAME_MS, MIN_LOOPBACK_FRAME_MS, MediaError, VideoDecoderBackend,
    VideoEncoderBackend,
};

use super::{DisplayServerKind, LoopbackBackendKind, MediaPlatformInfo, ScreenCaptureBackendKind};

/// Capture backend selection strategy on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WindowsCaptureMode {
    #[default]
    Auto,
    DxgiMonitor,
    WindowsGraphicsCapture,
}

/// Configuration options for DXGI Desktop Duplication capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DxgiDuplicationConfig {
    pub re_pace_last_frame_on_timeout: bool,
    pub auto_recover_on_access_lost: bool,
    pub include_cursor: bool,
}

impl Default for DxgiDuplicationConfig {
    fn default() -> Self {
        Self {
            re_pace_last_frame_on_timeout: true,
            auto_recover_on_access_lost: true,
            include_cursor: true,
        }
    }
}

/// Configuration options for Windows Graphics Capture (WGC).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WgcConfig {
    pub include_cursor: bool,
    pub draw_border: bool,
}

impl Default for WgcConfig {
    fn default() -> Self {
        Self {
            include_cursor: true,
            draw_border: true,
        }
    }
}

/// Configuration options for Windows WASAPI loopback audio capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WasapiLoopbackConfig {
    pub follow_default_render_device: bool,
    pub silence_padding_ms: u32,
    pub auto_rebind_on_invalidate: bool,
}

impl Default for WasapiLoopbackConfig {
    fn default() -> Self {
        Self {
            follow_default_render_device: true,
            silence_padding_ms: 10,
            auto_rebind_on_invalidate: true,
        }
    }
}

impl WasapiLoopbackConfig {
    /// Validates the WASAPI loopback configuration.
    pub fn validate(&self) -> Result<(), MediaError> {
        if !(MIN_LOOPBACK_FRAME_MS..=MAX_LOOPBACK_FRAME_MS).contains(&self.silence_padding_ms) {
            return Err(MediaError::InvalidParameter(format!(
                "wasapi silence_padding_ms {} must be within {MIN_LOOPBACK_FRAME_MS}..={MAX_LOOPBACK_FRAME_MS}",
                self.silence_padding_ms
            )));
        }
        Ok(())
    }
}

/// Returns static metadata describing Windows media backend capabilities.
pub fn platform_media_info() -> MediaPlatformInfo {
    const SCREEN_BACKENDS: &[ScreenCaptureBackendKind] = &[
        ScreenCaptureBackendKind::DxgiDesktopDuplication,
        ScreenCaptureBackendKind::WindowsGraphicsCapture,
    ];
    const LOOPBACK_BACKENDS: &[LoopbackBackendKind] = &[LoopbackBackendKind::WasapiLoopback];
    MediaPlatformInfo {
        os: "windows",
        display_server: DisplayServerKind::WindowsDesktop,
        screen_capture_backends: SCREEN_BACKENDS,
        loopback_backends: LOOPBACK_BACKENDS,
        encoder_priority: VideoEncoderBackend::fallback_order_for_windows(),
        decoder_priority: VideoDecoderBackend::fallback_order_for_windows(),
    }
}
