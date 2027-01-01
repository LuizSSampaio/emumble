//! Platform-specific screen capture and audio loopback seams behind `target_os` gates.
//!
//! Concrete Wayland Portal + PipeWire, X11 MIT-SHM, DXGI Desktop Duplication, WGC,
//! PipeWire/PulseAudio monitor loopback, and WASAPI loopback implementations land in
//! Phase 4 inside `platform::linux` and `platform::windows`.

use emumble_core::error::EmumbleError;

use crate::traits::{
    CaptureSourceInfo, LoopbackAudioConfig, LoopbackSourceInfo, ScreenCaptureConfig,
    VideoDecoderBackend, VideoEncoderBackend,
};

/// Linux media capture and loopback seam (Wayland Portal + PipeWire, X11 MIT-SHM).
#[cfg(target_os = "linux")]
pub mod linux;
/// Fallback media backend seam for platforms other than Linux and Windows.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub mod unsupported;
/// Windows media capture and loopback seam (DXGI Desktop Duplication, WGC, WASAPI loopback).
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

/// Low-level platform boundary for monitor and window capture.
pub trait ScreenCaptureBackend: Send + Sync {
    /// Returns the capture backend technology represented by this implementation.
    fn backend_kind(&self) -> ScreenCaptureBackendKind;

    /// Enumerates capturable monitors and windows.
    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError>;

    /// Begins capturing frames using the supplied configuration.
    fn begin_capture(&self, config: &ScreenCaptureConfig) -> Result<(), EmumbleError>;

    /// Ends any active capture session.
    fn end_capture(&self) -> Result<(), EmumbleError>;
}

/// Low-level platform boundary for system/desktop audio loopback capture.
pub trait LoopbackCaptureBackend: Send + Sync {
    /// Returns the loopback backend technology represented by this implementation.
    fn backend_kind(&self) -> LoopbackBackendKind;

    /// Enumerates available monitor or loopback sources.
    fn enumerate_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError>;

    /// Begins loopback audio capture using the supplied configuration.
    fn begin_loopback(&self, config: &LoopbackAudioConfig) -> Result<(), EmumbleError>;

    /// Ends any active loopback audio capture session.
    fn end_loopback(&self) -> Result<(), EmumbleError>;
}

/// Returns the static media backend metadata for the current compiled target OS.
pub fn current_platform_media_info() -> MediaPlatformInfo {
    #[cfg(target_os = "linux")]
    {
        linux::platform_media_info()
    }
    #[cfg(target_os = "windows")]
    {
        windows::platform_media_info()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        unsupported::platform_media_info()
    }
}
