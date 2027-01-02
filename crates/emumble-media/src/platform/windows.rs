//! Windows media capture and loopback HALs (DXGI Desktop Duplication, WGC, WASAPI loopback).

mod d3d11;
pub mod dxgi;
pub mod wasapi_loopback;
pub mod wgc;

use std::sync::Arc;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;
use tracing::debug;

use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, LoopbackHal, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::traits::{
    CaptureSourceInfo, CaptureSourceKind, CapturedVideoFrame, MAX_LOOPBACK_FRAME_MS,
    MIN_LOOPBACK_FRAME_MS, MediaError, ScreenCaptureConfig, ThumbnailPreview,
    validate_non_empty_id,
};

pub(super) const DXGI_MONITOR_PREFIX: &str = "dxgi-monitor:";
pub(super) const WGC_MONITOR_PREFIX: &str = "wgc-monitor:";
pub(super) const WGC_WINDOW_PREFIX: &str = "wgc-window:";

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

/// Combined Windows [`ScreenCaptureHal`] using DXGI Desktop Duplication for monitors
/// and Windows Graphics Capture for windows (with WGC monitor fallback).
#[derive(Debug, Clone, Default)]
pub struct WindowsAutoScreenCaptureHal {
    dxgi: dxgi::DxgiScreenCaptureHal,
    wgc: wgc::WgcScreenCaptureHal,
}

impl WindowsAutoScreenCaptureHal {
    /// Creates a combined DXGI (monitors) + WGC (windows/fallback) capture HAL.
    pub fn new(dxgi_config: DxgiDuplicationConfig, wgc_config: WgcConfig) -> Self {
        Self {
            dxgi: dxgi::DxgiScreenCaptureHal::new(dxgi_config),
            wgc: wgc::WgcScreenCaptureHal::new(wgc_config),
        }
    }
}

impl ScreenCaptureHal for WindowsAutoScreenCaptureHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        ScreenCaptureBackendKind::DxgiDesktopDuplication
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        let dxgi_res = self.dxgi.enumerate_sources();
        let wgc_res = self.wgc.enumerate_sources();

        match (dxgi_res, wgc_res) {
            (Ok(mut monitors), Ok(wgc_sources)) => {
                if monitors.is_empty() {
                    return Ok(wgc_sources);
                }
                monitors.extend(
                    wgc_sources
                        .into_iter()
                        .filter(|s| s.kind == CaptureSourceKind::Window),
                );
                Ok(monitors)
            }
            (Ok(monitors), Err(wgc_err)) => {
                debug!(error = %wgc_err, "wgc enumeration unavailable; returning dxgi monitors");
                Ok(monitors)
            }
            (Err(dxgi_err), Ok(wgc_sources)) => {
                debug!(error = %dxgi_err, "dxgi enumeration unavailable; falling back to wgc");
                Ok(wgc_sources)
            }
            (Err(dxgi_err), Err(_)) => Err(dxgi_err),
        }
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        if source_id.starts_with(DXGI_MONITOR_PREFIX) {
            self.dxgi.grab_thumbnail(source_id)
        } else if source_id.starts_with(WGC_MONITOR_PREFIX)
            || source_id.starts_with(WGC_WINDOW_PREFIX)
        {
            self.wgc.grab_thumbnail(source_id)
        } else {
            Err(MediaError::SourceNotFound(source_id.to_owned()).into())
        }
    }

    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        frame_tx: mpsc::Sender<CapturedVideoFrame>,
        event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        config.validate()?;
        if config.source_id.starts_with(DXGI_MONITOR_PREFIX) {
            self.dxgi.start_session(config, frame_tx, event_tx)
        } else if config.source_id.starts_with(WGC_MONITOR_PREFIX)
            || config.source_id.starts_with(WGC_WINDOW_PREFIX)
        {
            self.wgc.start_session(config, frame_tx, event_tx)
        } else {
            Err(MediaError::SourceNotFound(config.source_id.clone()).into())
        }
    }
}

/// Builds the default Windows [`ScreenCaptureHal`] (DXGI monitors + WGC windows/fallback).
pub fn default_screen_capture_hal() -> Arc<dyn ScreenCaptureHal> {
    Arc::new(WindowsAutoScreenCaptureHal::new(
        DxgiDuplicationConfig::default(),
        WgcConfig::default(),
    ))
}

/// Builds the default Windows [`LoopbackHal`] (WASAPI render-endpoint loopback).
pub fn default_loopback_hal() -> Arc<dyn LoopbackHal> {
    Arc::new(wasapi_loopback::WasapiLoopbackHal::new(
        WasapiLoopbackConfig::default(),
    ))
}
