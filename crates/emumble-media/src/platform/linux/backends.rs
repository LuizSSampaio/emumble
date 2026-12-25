//! Linux media capture and loopback backend implementations.

use emumble_core::error::EmumbleError;
use tracing::debug;

use super::{
    LinuxDisplayServer, LinuxLoopbackBackendConfig, WaylandPortalPipeWireConfig, X11MitShmConfig,
    detect_display_server,
};
use crate::platform::{
    LoopbackBackendKind, LoopbackCaptureBackend, ScreenCaptureBackend, ScreenCaptureBackendKind,
};
use crate::traits::{
    CaptureSourceInfo, LoopbackAudioConfig, LoopbackSourceInfo, MediaError, ScreenCaptureConfig,
};

/// Stub Linux screen capture backend seam dispatching on [`LinuxDisplayServer`].
#[derive(Debug, Clone)]
pub struct LinuxScreenCaptureBackend {
    display_server: LinuxDisplayServer,
    wayland_config: WaylandPortalPipeWireConfig,
    x11_config: X11MitShmConfig,
}

impl LinuxScreenCaptureBackend {
    /// Creates a new Linux screen capture seam for the specified display server.
    pub fn new(
        display_server: LinuxDisplayServer,
        wayland_config: WaylandPortalPipeWireConfig,
        x11_config: X11MitShmConfig,
    ) -> Self {
        Self {
            display_server,
            wayland_config,
            x11_config,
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
        match self.display_server {
            LinuxDisplayServer::Wayland => {
                self.wayland_config.validate()?;
                debug!("linux wayland enumerate_sources seam invoked");
                Err(MediaError::Unimplemented("wayland enumerate_sources").into())
            }
            LinuxDisplayServer::X11 => {
                debug!(
                    use_xrandr = self.x11_config.use_xrandr,
                    "linux x11 enumerate_sources seam invoked"
                );
                Err(MediaError::Unimplemented("x11 enumerate_sources").into())
            }
            LinuxDisplayServer::Unknown => Err(MediaError::BackendUnavailable(
                "no linux display server detected".to_owned(),
            )
            .into()),
        }
    }

    fn begin_capture(&self, config: &ScreenCaptureConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        match self.display_server {
            LinuxDisplayServer::Wayland => {
                self.wayland_config.validate()?;
                debug!(
                    source_id = %config.source_id,
                    target_fps = config.target_fps,
                    "linux wayland begin_capture seam invoked"
                );
                Err(MediaError::Unimplemented("wayland begin_capture").into())
            }
            LinuxDisplayServer::X11 => {
                debug!(
                    source_id = %config.source_id,
                    target_fps = config.target_fps,
                    include_cursor = self.x11_config.include_cursor,
                    use_xfixes = self.x11_config.use_xfixes,
                    "linux x11 begin_capture seam invoked"
                );
                Err(MediaError::Unimplemented("x11 begin_capture").into())
            }
            LinuxDisplayServer::Unknown => Err(MediaError::BackendUnavailable(
                "no linux display server detected".to_owned(),
            )
            .into()),
        }
    }

    fn end_capture(&self) -> Result<(), EmumbleError> {
        match self.display_server {
            LinuxDisplayServer::Wayland => {
                Err(MediaError::Unimplemented("wayland end_capture").into())
            }
            LinuxDisplayServer::X11 => Err(MediaError::Unimplemented("x11 end_capture").into()),
            LinuxDisplayServer::Unknown => Err(MediaError::BackendUnavailable(
                "no linux display server detected".to_owned(),
            )
            .into()),
        }
    }
}

/// Stub Linux loopback audio capture backend seam (PipeWire / PulseAudio `.monitor`).
#[derive(Debug, Clone, Default)]
pub struct LinuxLoopbackBackend {
    config: LinuxLoopbackBackendConfig,
}

impl LinuxLoopbackBackend {
    /// Creates a new Linux loopback capture seam with the supplied configuration.
    pub fn new(config: LinuxLoopbackBackendConfig) -> Self {
        Self { config }
    }

    /// Returns the configured Linux loopback backend options.
    pub fn config(&self) -> &LinuxLoopbackBackendConfig {
        &self.config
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
        debug!(
            prefer_pipewire = self.config.prefer_pipewire,
            "linux enumerate_loopback_sources seam invoked"
        );
        Err(MediaError::Unimplemented("linux enumerate_loopback_sources").into())
    }

    fn begin_loopback(&self, config: &LoopbackAudioConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        debug!(
            prefer_pipewire = self.config.prefer_pipewire,
            follow_default_sink = self.config.follow_default_sink,
            exclude_emumble_node = self.config.exclude_emumble_node,
            "linux begin_loopback seam invoked"
        );
        Err(MediaError::Unimplemented("linux begin_loopback").into())
    }

    fn end_loopback(&self) -> Result<(), EmumbleError> {
        debug!("linux end_loopback seam invoked");
        Err(MediaError::Unimplemented("linux end_loopback").into())
    }
}
