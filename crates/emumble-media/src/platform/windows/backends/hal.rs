//! Windows combined DXGI/WGC HAL wrapper and session slot helpers.

use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;
use tracing::debug;

use super::super::dxgi::DxgiScreenCaptureHal;
use super::super::wgc::WgcScreenCaptureHal;
use super::super::{DxgiDuplicationConfig, WgcConfig};
use crate::hal::{
    ActiveCaptureSession, ActiveLoopbackSession, CaptureSessionEvent, ScreenCaptureHal,
};
use crate::platform::ScreenCaptureBackendKind;
use crate::traits::{
    CaptureSourceInfo, CaptureSourceKind, CapturedVideoFrame, MediaError, ScreenCaptureConfig,
    ThumbnailPreview, validate_non_empty_id,
};

#[derive(Clone, Default)]
pub(super) struct CaptureSessionSlot(pub(super) Arc<Mutex<Option<Box<dyn ActiveCaptureSession>>>>);

impl std::fmt::Debug for CaptureSessionSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let active = self
            .0
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.source_id().to_owned()));
        f.debug_tuple("CaptureSessionSlot").field(&active).finish()
    }
}

#[derive(Clone, Default)]
pub(super) struct LoopbackSessionSlot(
    pub(super) Arc<Mutex<Option<Box<dyn ActiveLoopbackSession>>>>,
);

impl std::fmt::Debug for LoopbackSessionSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let active = self
            .0
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.device_id().to_owned()));
        f.debug_tuple("LoopbackSessionSlot").field(&active).finish()
    }
}

/// Combined Windows [`ScreenCaptureHal`] using DXGI Desktop Duplication for monitors
/// and Windows Graphics Capture for windows (with WGC monitor fallback).
#[derive(Debug, Clone, Default)]
pub struct WindowsAutoScreenCaptureHal {
    dxgi: DxgiScreenCaptureHal,
    wgc: WgcScreenCaptureHal,
}

impl WindowsAutoScreenCaptureHal {
    /// Creates a combined DXGI (monitors) + WGC (windows/fallback) capture HAL.
    pub fn new(dxgi_config: DxgiDuplicationConfig, wgc_config: WgcConfig) -> Self {
        Self {
            dxgi: DxgiScreenCaptureHal::new(dxgi_config),
            wgc: WgcScreenCaptureHal::new(wgc_config),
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
        if source_id.starts_with("dxgi-monitor:") {
            self.dxgi.grab_thumbnail(source_id)
        } else if source_id.starts_with("wgc-monitor:") || source_id.starts_with("wgc-window:") {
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
        if config.source_id.starts_with("dxgi-monitor:") {
            self.dxgi.start_session(config, frame_tx, event_tx)
        } else if config.source_id.starts_with("wgc-monitor:")
            || config.source_id.starts_with("wgc-window:")
        {
            self.wgc.start_session(config, frame_tx, event_tx)
        } else {
            Err(MediaError::SourceNotFound(config.source_id.clone()).into())
        }
    }
}
