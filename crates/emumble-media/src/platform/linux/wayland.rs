//! Wayland `xdg-desktop-portal` + PipeWire [`ScreenCaptureHal`] implementation.

mod mmap;
mod pipewire;
mod portal;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use self::pipewire::{PipeWireStreamParams, PipeWireVideoStream, start_pipewire_stream};
use self::portal::{PortalSessionHandle, open_portal_screencast};
use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::platform::linux::WaylandPortalPipeWireConfig;
use crate::traits::{
    CaptureSourceInfo, CaptureSourceKind, CapturedVideoFrame, MediaError, ScreenCaptureConfig,
    ThumbnailPreview, validate_non_empty_id,
};

const WAYLAND_PORTAL_SOURCE_ID: &str = "wayland-portal";

/// Wayland Portal + PipeWire [`ScreenCaptureHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct WaylandScreenCaptureHal {
    config: WaylandPortalPipeWireConfig,
}

impl WaylandScreenCaptureHal {
    /// Creates a new Wayland screen capture HAL with the supplied configuration.
    pub fn new(config: WaylandPortalPipeWireConfig) -> Self {
        Self { config }
    }

    /// Returns the Wayland Portal + PipeWire options.
    pub fn config(&self) -> &WaylandPortalPipeWireConfig {
        &self.config
    }
}

struct WaylandCaptureSession {
    source_id: String,
    restore_token: Option<String>,
    _pipewire: PipeWireVideoStream,
    _portal: PortalSessionHandle,
}

impl ActiveCaptureSession for WaylandCaptureSession {
    fn source_id(&self) -> &str {
        &self.source_id
    }

    fn restore_token(&self) -> Option<String> {
        self.restore_token.clone()
    }
}

impl ScreenCaptureHal for WaylandScreenCaptureHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        ScreenCaptureBackendKind::WaylandPortalPipeWire
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        self.config.validate()?;
        // Returns the logical portal entry without opening the interactive modal prematurely.
        Ok(vec![CaptureSourceInfo {
            id: WAYLAND_PORTAL_SOURCE_ID.to_owned(),
            title: "Wayland Screen / Window Picker (Portal)".to_owned(),
            kind: CaptureSourceKind::Monitor,
            width: 1920,
            height: 1080,
        }])
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        if source_id != WAYLAND_PORTAL_SOURCE_ID {
            return Err(MediaError::SourceNotFound(source_id.to_owned()).into());
        }
        // Wayland portal capture requires explicit user consent via the modal picker.
        Ok(None)
    }

    #[cfg(target_os = "linux")]
    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        frame_tx: mpsc::Sender<CapturedVideoFrame>,
        event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        self.config.validate()?;
        config.validate()?;
        if config.source_id != WAYLAND_PORTAL_SOURCE_ID {
            return Err(MediaError::SourceNotFound(config.source_id.clone()).into());
        }

        let portal = open_portal_screencast(&self.config, config, event_tx.clone())?;
        let restore_token = portal.restore_token.clone();
        if let Some(token) = restore_token.clone() {
            let _ = event_tx.try_send(CaptureSessionEvent::RestoreTokenUpdated { token });
        }

        let fd = portal.pipewire_fd.try_clone().map_err(|err| {
            MediaError::BackendUnavailable(format!("failed to duplicate PipeWire fd: {err}"))
        })?;
        let pipewire = start_pipewire_stream(PipeWireStreamParams {
            pw_fd: fd,
            node_id: portal.node_id,
            pipewire_serial: portal.pipewire_serial,
            source_id: config.source_id.clone(),
            target_fps: config.target_fps,
            include_cursor: config.include_cursor,
            preferred_format: config.preferred_format,
            frame_tx,
            event_tx,
        })?;

        Ok(Box::new(WaylandCaptureSession {
            source_id: config.source_id.clone(),
            restore_token,
            _pipewire: pipewire,
            _portal: portal,
        }))
    }
}
