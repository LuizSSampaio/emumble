//! Windows media capture and loopback seam (DXGI Desktop Duplication, WGC, WASAPI loopback).

use emumble_core::error::EmumbleError;
use tracing::debug;

use crate::traits::{
    CaptureSourceInfo, LoopbackAudioConfig, LoopbackSourceInfo, MAX_LOOPBACK_FRAME_MS,
    MIN_LOOPBACK_FRAME_MS, MediaError, ScreenCaptureConfig, VideoDecoderBackend,
    VideoEncoderBackend,
};

use super::{
    DisplayServerKind, LoopbackBackendKind, LoopbackCaptureBackend, MediaPlatformInfo,
    ScreenCaptureBackend, ScreenCaptureBackendKind,
};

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

/// Stub Windows screen capture backend seam for DXGI / WGC integration.
#[derive(Debug, Clone, Default)]
pub struct WindowsScreenCaptureBackend {
    mode: WindowsCaptureMode,
    dxgi_config: DxgiDuplicationConfig,
    wgc_config: WgcConfig,
}

impl WindowsScreenCaptureBackend {
    /// Creates a new Windows screen capture seam.
    pub fn new(
        mode: WindowsCaptureMode,
        dxgi_config: DxgiDuplicationConfig,
        wgc_config: WgcConfig,
    ) -> Self {
        Self {
            mode,
            dxgi_config,
            wgc_config,
        }
    }

    /// Returns the configured Windows capture mode.
    pub fn mode(&self) -> WindowsCaptureMode {
        self.mode
    }

    /// Returns the DXGI Desktop Duplication options.
    pub fn dxgi_config(&self) -> &DxgiDuplicationConfig {
        &self.dxgi_config
    }

    /// Returns the Windows Graphics Capture options.
    pub fn wgc_config(&self) -> &WgcConfig {
        &self.wgc_config
    }
}

impl ScreenCaptureBackend for WindowsScreenCaptureBackend {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        match self.mode {
            WindowsCaptureMode::Auto | WindowsCaptureMode::DxgiMonitor => {
                ScreenCaptureBackendKind::DxgiDesktopDuplication
            }
            WindowsCaptureMode::WindowsGraphicsCapture => {
                ScreenCaptureBackendKind::WindowsGraphicsCapture
            }
        }
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        debug!(mode = ?self.mode, "windows enumerate_sources seam invoked");
        Err(MediaError::Unimplemented("windows enumerate_sources").into())
    }

    fn begin_capture(&self, config: &ScreenCaptureConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        debug!(
            mode = ?self.mode,
            source_id = %config.source_id,
            target_fps = config.target_fps,
            dxgi_auto_recover = self.dxgi_config.auto_recover_on_access_lost,
            wgc_draw_border = self.wgc_config.draw_border,
            "windows begin_capture seam invoked"
        );
        Err(MediaError::Unimplemented("windows begin_capture").into())
    }

    fn end_capture(&self) -> Result<(), EmumbleError> {
        debug!(mode = ?self.mode, "windows end_capture seam invoked");
        Err(MediaError::Unimplemented("windows end_capture").into())
    }
}

/// Stub Windows loopback audio capture backend seam (WASAPI loopback).
#[derive(Debug, Clone, Default)]
pub struct WindowsLoopbackBackend {
    config: WasapiLoopbackConfig,
}

impl WindowsLoopbackBackend {
    /// Creates a new Windows WASAPI loopback seam with the supplied configuration.
    pub fn new(config: WasapiLoopbackConfig) -> Self {
        Self { config }
    }

    /// Returns the configured WASAPI loopback options.
    pub fn config(&self) -> &WasapiLoopbackConfig {
        &self.config
    }
}

impl LoopbackCaptureBackend for WindowsLoopbackBackend {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::WasapiLoopback
    }

    fn enumerate_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        self.config.validate()?;
        debug!(
            follow_default = self.config.follow_default_render_device,
            "windows enumerate_loopback_sources seam invoked"
        );
        Err(MediaError::Unimplemented("windows enumerate_loopback_sources").into())
    }

    fn begin_loopback(&self, config: &LoopbackAudioConfig) -> Result<(), EmumbleError> {
        self.config.validate()?;
        config.validate()?;
        debug!(
            silence_padding_ms = self.config.silence_padding_ms,
            auto_rebind = self.config.auto_rebind_on_invalidate,
            "windows begin_loopback seam invoked"
        );
        Err(MediaError::Unimplemented("windows begin_loopback").into())
    }

    fn end_loopback(&self) -> Result<(), EmumbleError> {
        debug!("windows end_loopback seam invoked");
        Err(MediaError::Unimplemented("windows end_loopback").into())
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
