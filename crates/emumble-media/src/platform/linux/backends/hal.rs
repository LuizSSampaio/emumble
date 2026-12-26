//! Linux HAL selection wrappers (`UnsupportedScreenCaptureHal`, PipeWire-to-PulseAudio fallback).

use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;
use tracing::debug;

use super::super::LinuxLoopbackBackendConfig;
use super::super::pa_loopback::PulseAudioLoopbackHal;
use super::super::pw_loopback::PipeWireLoopbackHal;
use crate::hal::{
    ActiveCaptureSession, ActiveLoopbackSession, CaptureSessionEvent, LoopbackHal,
    LoopbackSessionEvent, RawLoopbackChunk, ScreenCaptureHal,
};
use crate::platform::{LoopbackBackendKind, ScreenCaptureBackendKind};
use crate::traits::{
    CaptureSourceInfo, CapturedVideoFrame, LoopbackAudioConfig, LoopbackSourceInfo, MediaError,
    ScreenCaptureConfig, ThumbnailPreview, validate_non_empty_id,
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

/// Safe [`ScreenCaptureHal`] for headless Linux environments without Wayland or X11.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedScreenCaptureHal;

impl ScreenCaptureHal for UnsupportedScreenCaptureHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        ScreenCaptureBackendKind::Unsupported
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        Err(MediaError::BackendUnavailable("no linux display server detected".to_owned()).into())
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        Err(MediaError::BackendUnavailable("no linux display server detected".to_owned()).into())
    }

    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        _frame_tx: mpsc::Sender<CapturedVideoFrame>,
        _event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        config.validate()?;
        Err(MediaError::BackendUnavailable("no linux display server detected".to_owned()).into())
    }
}

/// PipeWire monitor [`LoopbackHal`] that transparently falls back to PulseAudio when
/// PipeWire is unavailable on the host.
#[derive(Debug, Clone, Default)]
pub(super) struct PipeWireWithPulseFallbackHal {
    pub(super) config: LinuxLoopbackBackendConfig,
}

impl LoopbackHal for PipeWireWithPulseFallbackHal {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::PipeWireMonitor
    }

    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        match PipeWireLoopbackHal::new(self.config).enumerate_sources() {
            Ok(sources) => Ok(sources),
            Err(pw_err) => {
                debug!(
                    error = %pw_err,
                    "pipewire loopback enumeration unavailable; falling back to pulseaudio"
                );
                PulseAudioLoopbackHal::new(self.config).enumerate_sources()
            }
        }
    }

    fn start_session(
        &self,
        config: &LoopbackAudioConfig,
        raw_tx: mpsc::Sender<RawLoopbackChunk>,
        event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
        config.validate()?;
        match PipeWireLoopbackHal::new(self.config).start_session(
            config,
            raw_tx.clone(),
            event_tx.clone(),
        ) {
            Ok(session) => Ok(session),
            Err(pw_err) => {
                debug!(
                    error = %pw_err,
                    "pipewire loopback session unavailable; falling back to pulseaudio"
                );
                PulseAudioLoopbackHal::new(self.config).start_session(config, raw_tx, event_tx)
            }
        }
    }
}
