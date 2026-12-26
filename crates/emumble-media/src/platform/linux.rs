//! Linux media capture and loopback seam (Wayland Portal + PipeWire, X11 MIT-SHM).

mod backends;
pub mod pa_loopback;
pub mod pw_loopback;
pub mod wayland;
pub mod x11;

pub use backends::{
    LinuxLoopbackBackend, LinuxScreenCaptureBackend, UnsupportedScreenCaptureHal,
    default_loopback_hal, default_screen_capture_hal,
};

use crate::traits::{MediaError, VideoDecoderBackend, VideoEncoderBackend, validate_non_empty_id};

use super::{DisplayServerKind, LoopbackBackendKind, MediaPlatformInfo, ScreenCaptureBackendKind};

/// Detected Linux display server protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinuxDisplayServer {
    Wayland,
    X11,
    Unknown,
}

impl LinuxDisplayServer {
    /// Maps this Linux display server to the cross-platform enum.
    pub const fn as_display_server_kind(self) -> DisplayServerKind {
        match self {
            Self::Wayland => DisplayServerKind::Wayland,
            Self::X11 => DisplayServerKind::X11,
            Self::Unknown => DisplayServerKind::Unknown,
        }
    }
}

/// Detects the Linux display server from injectable environment values.
///
/// Precedence:
/// 1. `XDG_SESSION_TYPE == "wayland"` (trimmed, ASCII case-insensitive) -> `Wayland`
/// 2. `XDG_SESSION_TYPE == "x11"` (trimmed, ASCII case-insensitive) -> `X11`
/// 3. Non-empty trimmed `WAYLAND_DISPLAY` -> `Wayland`
/// 4. Non-empty trimmed `DISPLAY` -> `X11`
/// 5. Otherwise `Unknown`
///
/// Note that in nested sessions where `XDG_SESSION_TYPE` is explicitly `"x11"` even
/// while `WAYLAND_DISPLAY` is set, the explicit `XDG_SESSION_TYPE` wins.
pub fn detect_display_server_from(
    wayland_display: Option<&str>,
    xdg_session_type: Option<&str>,
    display: Option<&str>,
) -> LinuxDisplayServer {
    if let Some(session_type) = xdg_session_type.map(str::trim) {
        if session_type.eq_ignore_ascii_case("wayland") {
            return LinuxDisplayServer::Wayland;
        }
        if session_type.eq_ignore_ascii_case("x11") {
            return LinuxDisplayServer::X11;
        }
    }

    if wayland_display.is_some_and(|v| !v.trim().is_empty()) {
        return LinuxDisplayServer::Wayland;
    }
    if display.is_some_and(|v| !v.trim().is_empty()) {
        return LinuxDisplayServer::X11;
    }

    LinuxDisplayServer::Unknown
}

/// Detects the active Linux display server using read-only environment lookups.
pub fn detect_display_server() -> LinuxDisplayServer {
    let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();
    let xdg_session_type = std::env::var("XDG_SESSION_TYPE").ok();
    let display = std::env::var("DISPLAY").ok();
    detect_display_server_from(
        wayland_display.as_deref(),
        xdg_session_type.as_deref(),
        display.as_deref(),
    )
}

/// Configuration options for Wayland `xdg-desktop-portal` + PipeWire screen capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaylandPortalPipeWireConfig {
    pub cursor_mode_embedded: bool,
    pub persist_restore_token: bool,
    pub restore_token: Option<String>,
}

impl Default for WaylandPortalPipeWireConfig {
    fn default() -> Self {
        Self {
            cursor_mode_embedded: true,
            persist_restore_token: true,
            restore_token: None,
        }
    }
}

impl WaylandPortalPipeWireConfig {
    /// Validates the optional portal restore token if present.
    pub fn validate(&self) -> Result<(), MediaError> {
        if let Some(token) = &self.restore_token {
            validate_non_empty_id("restore_token", token)?;
        }
        Ok(())
    }
}

/// Configuration options for X11 MIT-SHM + XRandR + XFixes screen capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct X11MitShmConfig {
    pub include_cursor: bool,
    pub use_xrandr: bool,
    pub use_xfixes: bool,
}

impl Default for X11MitShmConfig {
    fn default() -> Self {
        Self {
            include_cursor: true,
            use_xrandr: true,
            use_xfixes: true,
        }
    }
}

/// Configuration options for Linux PipeWire / PulseAudio `.monitor` loopback capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinuxLoopbackBackendConfig {
    pub follow_default_sink: bool,
    pub exclude_emumble_node: bool,
    pub prefer_pipewire: bool,
}

impl Default for LinuxLoopbackBackendConfig {
    fn default() -> Self {
        Self {
            follow_default_sink: true,
            exclude_emumble_node: true,
            prefer_pipewire: true,
        }
    }
}

/// Returns static metadata describing Linux media backend capabilities.
pub fn platform_media_info() -> MediaPlatformInfo {
    const SCREEN_BACKENDS: &[ScreenCaptureBackendKind] = &[
        ScreenCaptureBackendKind::WaylandPortalPipeWire,
        ScreenCaptureBackendKind::X11MitShm,
    ];
    const LOOPBACK_BACKENDS: &[LoopbackBackendKind] = &[
        LoopbackBackendKind::PipeWireMonitor,
        LoopbackBackendKind::PulseAudioMonitor,
    ];
    MediaPlatformInfo {
        os: "linux",
        display_server: detect_display_server().as_display_server_kind(),
        screen_capture_backends: SCREEN_BACKENDS,
        loopback_backends: LOOPBACK_BACKENDS,
        encoder_priority: VideoEncoderBackend::fallback_order_for_linux(),
        decoder_priority: VideoDecoderBackend::fallback_order_for_linux(),
    }
}
