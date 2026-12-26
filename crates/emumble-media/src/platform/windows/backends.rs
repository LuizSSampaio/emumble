//! Windows media capture and loopback backend implementations and HAL wiring.

mod hal;

use std::sync::Arc;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use self::hal::{CaptureSessionSlot, LoopbackSessionSlot};
use super::dxgi::DxgiScreenCaptureHal;
use super::wasapi_loopback::WasapiLoopbackHal;
use super::wgc::WgcScreenCaptureHal;
use super::{DxgiDuplicationConfig, WasapiLoopbackConfig, WgcConfig, WindowsCaptureMode};
use crate::hal::{LoopbackHal, ScreenCaptureHal};
use crate::platform::{
    LoopbackBackendKind, LoopbackCaptureBackend, ScreenCaptureBackend, ScreenCaptureBackendKind,
};
use crate::traits::{
    CaptureSourceInfo, LoopbackAudioConfig, LoopbackSourceInfo, ScreenCaptureConfig,
};

pub use hal::WindowsAutoScreenCaptureHal;

/// Selects the default lazy Windows [`ScreenCaptureHal`] (DXGI monitors + WGC windows).
pub fn default_screen_capture_hal() -> Arc<dyn ScreenCaptureHal> {
    WindowsScreenCaptureBackend::default().build_hal()
}

/// Selects the default lazy Windows [`LoopbackHal`] (WASAPI loopback).
pub fn default_loopback_hal() -> Arc<dyn LoopbackHal> {
    WindowsLoopbackBackend::default().build_hal()
}

/// Windows screen capture backend dispatching on [`WindowsCaptureMode`].
#[derive(Debug, Clone, Default)]
pub struct WindowsScreenCaptureBackend {
    mode: WindowsCaptureMode,
    dxgi_config: DxgiDuplicationConfig,
    wgc_config: WgcConfig,
    active_session: CaptureSessionSlot,
}

impl WindowsScreenCaptureBackend {
    /// Creates a new Windows screen capture backend.
    pub fn new(
        mode: WindowsCaptureMode,
        dxgi_config: DxgiDuplicationConfig,
        wgc_config: WgcConfig,
    ) -> Self {
        Self {
            mode,
            dxgi_config,
            wgc_config,
            active_session: CaptureSessionSlot::default(),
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

    /// Builds the concrete [`ScreenCaptureHal`] selected by this backend configuration.
    pub fn build_hal(&self) -> Arc<dyn ScreenCaptureHal> {
        match self.mode {
            WindowsCaptureMode::Auto => Arc::new(WindowsAutoScreenCaptureHal::new(
                self.dxgi_config,
                self.wgc_config,
            )),
            WindowsCaptureMode::DxgiMonitor => {
                Arc::new(DxgiScreenCaptureHal::new(self.dxgi_config))
            }
            WindowsCaptureMode::WindowsGraphicsCapture => {
                Arc::new(WgcScreenCaptureHal::new(self.wgc_config))
            }
        }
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
        self.build_hal().enumerate_sources()
    }

    fn begin_capture(&self, config: &ScreenCaptureConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        let hal = self.build_hal();
        let (frame_tx, _frame_rx) = mpsc::channel(8);
        let (event_tx, _event_rx) = mpsc::channel(8);
        let session = hal.start_session(config, frame_tx, event_tx)?;
        *self
            .active_session
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(session);
        Ok(())
    }

    fn end_capture(&self) -> Result<(), EmumbleError> {
        self.active_session
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        Ok(())
    }
}

/// Windows loopback audio capture backend (WASAPI loopback).
#[derive(Debug, Clone, Default)]
pub struct WindowsLoopbackBackend {
    config: WasapiLoopbackConfig,
    active_session: LoopbackSessionSlot,
}

impl WindowsLoopbackBackend {
    /// Creates a new Windows WASAPI loopback backend with the supplied configuration.
    pub fn new(config: WasapiLoopbackConfig) -> Self {
        Self {
            config,
            active_session: LoopbackSessionSlot::default(),
        }
    }

    /// Returns the configured WASAPI loopback options.
    pub fn config(&self) -> &WasapiLoopbackConfig {
        &self.config
    }

    /// Builds the concrete [`LoopbackHal`] selected by this backend configuration.
    pub fn build_hal(&self) -> Arc<dyn LoopbackHal> {
        Arc::new(WasapiLoopbackHal::new(self.config))
    }
}

impl LoopbackCaptureBackend for WindowsLoopbackBackend {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::WasapiLoopback
    }

    fn enumerate_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        self.config.validate()?;
        self.build_hal().enumerate_sources()
    }

    fn begin_loopback(&self, config: &LoopbackAudioConfig) -> Result<(), EmumbleError> {
        self.config.validate()?;
        config.validate()?;
        let hal = self.build_hal();
        let (raw_tx, _raw_rx) = mpsc::channel(16);
        let (event_tx, _event_rx) = mpsc::channel(8);
        let session = hal.start_session(config, raw_tx, event_tx)?;
        *self
            .active_session
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(session);
        Ok(())
    }

    fn end_loopback(&self) -> Result<(), EmumbleError> {
        self.active_session
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        Ok(())
    }
}
