//! Linux media capture and loopback backend implementations and HAL wiring.

mod hal;

use std::sync::Arc;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use self::hal::{CaptureSessionSlot, LoopbackSessionSlot, PipeWireWithPulseFallbackHal};
use super::pa_loopback::PulseAudioLoopbackHal;
use super::wayland::WaylandScreenCaptureHal;
use super::x11::X11ScreenCaptureHal;
use super::{
    LinuxDisplayServer, LinuxLoopbackBackendConfig, WaylandPortalPipeWireConfig, X11MitShmConfig,
    detect_display_server,
};
use crate::hal::{LoopbackHal, ScreenCaptureHal};
use crate::platform::{
    LoopbackBackendKind, LoopbackCaptureBackend, ScreenCaptureBackend, ScreenCaptureBackendKind,
};
use crate::traits::{
    CaptureSourceInfo, LoopbackAudioConfig, LoopbackSourceInfo, MediaError, ScreenCaptureConfig,
};

pub use hal::UnsupportedScreenCaptureHal;

/// Selects the default Linux [`ScreenCaptureHal`] for the runtime display server without
/// opening any display-server or portal connections.
pub fn default_screen_capture_hal() -> Arc<dyn ScreenCaptureHal> {
    LinuxScreenCaptureBackend::default().build_hal()
}

/// Selects the default Linux [`LoopbackHal`] (PipeWire with PulseAudio fallback) without
/// opening any audio daemon connections.
pub fn default_loopback_hal() -> Arc<dyn LoopbackHal> {
    LinuxLoopbackBackend::default().build_hal()
}

/// Linux screen capture backend dispatching on [`LinuxDisplayServer`].
#[derive(Debug, Clone)]
pub struct LinuxScreenCaptureBackend {
    display_server: LinuxDisplayServer,
    wayland_config: WaylandPortalPipeWireConfig,
    x11_config: X11MitShmConfig,
    active_session: CaptureSessionSlot,
}

impl LinuxScreenCaptureBackend {
    /// Creates a new Linux screen capture backend for the specified display server.
    pub fn new(
        display_server: LinuxDisplayServer,
        wayland_config: WaylandPortalPipeWireConfig,
        x11_config: X11MitShmConfig,
    ) -> Self {
        Self {
            display_server,
            wayland_config,
            x11_config,
            active_session: CaptureSessionSlot::default(),
        }
    }

    /// Returns the configured display server target.
    pub fn display_server(&self) -> LinuxDisplayServer {
        self.display_server
    }

    /// Returns the Wayland Portal + PipeWire options.
    pub fn wayland_config(&self) -> &WaylandPortalPipeWireConfig {
        &self.wayland_config
    }

    /// Returns the X11 MIT-SHM options.
    pub fn x11_config(&self) -> &X11MitShmConfig {
        &self.x11_config
    }

    /// Builds the concrete [`ScreenCaptureHal`] selected by this backend configuration.
    pub fn build_hal(&self) -> Arc<dyn ScreenCaptureHal> {
        match self.display_server {
            LinuxDisplayServer::Wayland => {
                Arc::new(WaylandScreenCaptureHal::new(self.wayland_config.clone()))
            }
            LinuxDisplayServer::X11 => Arc::new(X11ScreenCaptureHal::new(self.x11_config)),
            LinuxDisplayServer::Unknown => Arc::new(UnsupportedScreenCaptureHal),
        }
    }
}

impl Default for LinuxScreenCaptureBackend {
    fn default() -> Self {
        Self::new(
            detect_display_server(),
            WaylandPortalPipeWireConfig::default(),
            X11MitShmConfig::default(),
        )
    }
}

impl ScreenCaptureBackend for LinuxScreenCaptureBackend {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        match self.display_server {
            LinuxDisplayServer::Wayland => ScreenCaptureBackendKind::WaylandPortalPipeWire,
            LinuxDisplayServer::X11 => ScreenCaptureBackendKind::X11MitShm,
            LinuxDisplayServer::Unknown => ScreenCaptureBackendKind::Unsupported,
        }
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        if self.display_server == LinuxDisplayServer::Wayland {
            self.wayland_config.validate()?;
        }
        self.build_hal().enumerate_sources()
    }

    fn begin_capture(&self, config: &ScreenCaptureConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        if self.display_server == LinuxDisplayServer::Wayland {
            self.wayland_config.validate()?;
        }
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
        if self.display_server == LinuxDisplayServer::Unknown {
            return Err(MediaError::BackendUnavailable(
                "no linux display server detected".to_owned(),
            )
            .into());
        }
        self.active_session
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        Ok(())
    }
}

/// Linux loopback audio capture backend (PipeWire with PulseAudio `.monitor` fallback).
#[derive(Debug, Clone, Default)]
pub struct LinuxLoopbackBackend {
    config: LinuxLoopbackBackendConfig,
    active_session: LoopbackSessionSlot,
}

impl LinuxLoopbackBackend {
    /// Creates a new Linux loopback capture backend with the supplied configuration.
    pub fn new(config: LinuxLoopbackBackendConfig) -> Self {
        Self {
            config,
            active_session: LoopbackSessionSlot::default(),
        }
    }

    /// Returns the configured Linux loopback backend options.
    pub fn config(&self) -> &LinuxLoopbackBackendConfig {
        &self.config
    }

    /// Builds the concrete [`LoopbackHal`] selected by this backend configuration.
    pub fn build_hal(&self) -> Arc<dyn LoopbackHal> {
        if self.config.prefer_pipewire {
            Arc::new(PipeWireWithPulseFallbackHal {
                config: self.config,
            })
        } else {
            Arc::new(PulseAudioLoopbackHal::new(self.config))
        }
    }
}

impl LoopbackCaptureBackend for LinuxLoopbackBackend {
    fn backend_kind(&self) -> LoopbackBackendKind {
        if self.config.prefer_pipewire {
            LoopbackBackendKind::PipeWireMonitor
        } else {
            LoopbackBackendKind::PulseAudioMonitor
        }
    }

    fn enumerate_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        self.build_hal().enumerate_sources()
    }

    fn begin_loopback(&self, config: &LoopbackAudioConfig) -> Result<(), EmumbleError> {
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
