//! Platform-specific screen capture and audio loopback HALs behind `target_os` gates.

use std::sync::Arc;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use crate::hal::{
    ActiveCaptureSession, ActiveLoopbackSession, CaptureSessionEvent, LoopbackHal,
    LoopbackSessionEvent, RawLoopbackChunk, ScreenCaptureHal,
};
use crate::traits::{
    CaptureSourceInfo, CapturedVideoFrame, LoopbackAudioConfig, LoopbackSourceInfo, MediaError,
    ScreenCaptureConfig, ThumbnailPreview, VideoDecoderBackend, VideoEncoderBackend,
    validate_non_empty_id,
};

/// Shared safe helpers for threaded capture/loopback sessions and frame packaging.
pub(crate) mod session;

/// Linux media capture and loopback HALs (Wayland Portal + PipeWire, X11 MIT-SHM, PA/PW).
#[cfg(target_os = "linux")]
pub mod linux;
/// Windows media capture and loopback HALs (DXGI Desktop Duplication, WGC, WASAPI loopback).
#[cfg(target_os = "windows")]
pub mod windows;

/// Identified desktop windowing or display server environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisplayServerKind {
    Wayland,
    X11,
    WindowsDesktop,
    Unknown,
}

impl DisplayServerKind {
    /// Returns `true` when the display server provides its own interactive screen/window picker.
    pub const fn has_native_display_selector(self) -> bool {
        matches!(self, Self::Wayland)
    }
}

/// Screen/window capture backend technology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScreenCaptureBackendKind {
    WaylandPortalPipeWire,
    X11MitShm,
    DxgiDesktopDuplication,
    WindowsGraphicsCapture,
    Unsupported,
}

impl ScreenCaptureBackendKind {
    /// Returns `true` when this capture backend delegates source selection to an OS dialog.
    pub const fn has_native_display_selector(self) -> bool {
        matches!(self, Self::WaylandPortalPipeWire)
    }
}

/// Desktop/system audio loopback backend technology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoopbackBackendKind {
    PipeWireMonitor,
    PulseAudioMonitor,
    WasapiLoopback,
    Unsupported,
}

/// Static capability descriptor for the current target's media backend stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaPlatformInfo {
    pub os: &'static str,
    pub display_server: DisplayServerKind,
    pub screen_capture_backends: &'static [ScreenCaptureBackendKind],
    pub loopback_backends: &'static [LoopbackBackendKind],
    pub encoder_priority: &'static [VideoEncoderBackend],
    pub decoder_priority: &'static [VideoDecoderBackend],
}

/// Fallback [`ScreenCaptureHal`] returning [`MediaError::BackendUnavailable`] with an explicit message.
#[derive(Debug, Default)]
pub struct UnsupportedScreenCaptureHal {
    reason: &'static str,
}

impl UnsupportedScreenCaptureHal {
    /// Creates an unsupported screen capture HAL reporting `reason`.
    pub const fn new(reason: &'static str) -> Self {
        Self { reason }
    }
}

impl ScreenCaptureHal for UnsupportedScreenCaptureHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        ScreenCaptureBackendKind::Unsupported
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        Err(MediaError::BackendUnavailable(self.reason.to_owned()).into())
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        Err(MediaError::BackendUnavailable(self.reason.to_owned()).into())
    }

    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        _frame_tx: mpsc::Sender<CapturedVideoFrame>,
        _event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        config.validate()?;
        Err(MediaError::BackendUnavailable(self.reason.to_owned()).into())
    }
}

/// Fallback [`LoopbackHal`] returning [`MediaError::BackendUnavailable`] with an explicit message.
#[derive(Debug, Default)]
pub struct UnsupportedLoopbackHal {
    reason: &'static str,
}

impl UnsupportedLoopbackHal {
    /// Creates an unsupported loopback HAL reporting `reason`.
    pub const fn new(reason: &'static str) -> Self {
        Self { reason }
    }
}

impl LoopbackHal for UnsupportedLoopbackHal {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::Unsupported
    }

    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        Err(MediaError::BackendUnavailable(self.reason.to_owned()).into())
    }

    fn start_session(
        &self,
        config: &LoopbackAudioConfig,
        _raw_tx: mpsc::Sender<RawLoopbackChunk>,
        _event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
        config.validate()?;
        Err(MediaError::BackendUnavailable(self.reason.to_owned()).into())
    }
}

/// Returns the default platform [`ScreenCaptureHal`] for the current target OS.
pub fn default_screen_capture_hal() -> Arc<dyn ScreenCaptureHal> {
    #[cfg(target_os = "linux")]
    {
        linux::default_screen_capture_hal()
    }
    #[cfg(target_os = "windows")]
    {
        windows::default_screen_capture_hal()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Arc::new(UnsupportedScreenCaptureHal::new("unsupported platform"))
    }
}

/// Returns the default platform [`LoopbackHal`] for the current target OS.
pub fn default_loopback_hal() -> Arc<dyn LoopbackHal> {
    #[cfg(target_os = "linux")]
    {
        linux::default_loopback_hal()
    }
    #[cfg(target_os = "windows")]
    {
        windows::default_loopback_hal()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Arc::new(UnsupportedLoopbackHal::new("unsupported platform"))
    }
}

/// Returns static platform media backend metadata for the current target OS.
pub fn current_platform_media_info() -> MediaPlatformInfo {
    #[cfg(target_os = "linux")]
    {
        MediaPlatformInfo {
            os: "linux",
            display_server: linux::detect_display_server().as_display_server_kind(),
            screen_capture_backends: &[
                ScreenCaptureBackendKind::WaylandPortalPipeWire,
                ScreenCaptureBackendKind::X11MitShm,
            ],
            loopback_backends: &[
                LoopbackBackendKind::PipeWireMonitor,
                LoopbackBackendKind::PulseAudioMonitor,
            ],
            encoder_priority: VideoEncoderBackend::fallback_order_for_linux(),
            decoder_priority: VideoDecoderBackend::fallback_order_for_linux(),
        }
    }
    #[cfg(target_os = "windows")]
    {
        MediaPlatformInfo {
            os: "windows",
            display_server: DisplayServerKind::WindowsDesktop,
            screen_capture_backends: &[
                ScreenCaptureBackendKind::DxgiDesktopDuplication,
                ScreenCaptureBackendKind::WindowsGraphicsCapture,
            ],
            loopback_backends: &[LoopbackBackendKind::WasapiLoopback],
            encoder_priority: VideoEncoderBackend::fallback_order_for_windows(),
            decoder_priority: VideoDecoderBackend::fallback_order_for_windows(),
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        MediaPlatformInfo {
            os: std::env::consts::OS,
            display_server: DisplayServerKind::Unknown,
            screen_capture_backends: &[ScreenCaptureBackendKind::Unsupported],
            loopback_backends: &[LoopbackBackendKind::Unsupported],
            encoder_priority: &[],
            decoder_priority: &[],
        }
    }
}
