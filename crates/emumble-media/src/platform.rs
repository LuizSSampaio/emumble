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

/// Identified desktop windowing or display server environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisplayServerKind {
    Wayland,
    X11,
    WindowsDesktop,
    Unknown,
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

/// Linux media capture and loopback seam (Wayland Portal + PipeWire, X11 MIT-SHM).
#[cfg(target_os = "linux")]
pub mod linux {
    use emumble_core::error::EmumbleError;
    use tracing::debug;

    use crate::traits::{
        CaptureSourceInfo, LoopbackAudioConfig, LoopbackSourceInfo, MediaError,
        ScreenCaptureConfig, VideoDecoderBackend, VideoEncoderBackend, validate_non_empty_id,
    };

    use super::{
        DisplayServerKind, LoopbackBackendKind, LoopbackCaptureBackend, MediaPlatformInfo,
        ScreenCaptureBackend, ScreenCaptureBackendKind,
    };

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
}

/// Windows media capture and loopback seam (DXGI Desktop Duplication, WGC, WASAPI loopback).
#[cfg(target_os = "windows")]
pub mod windows {
    use emumble_core::error::EmumbleError;
    use tracing::debug;

    use crate::traits::{
        CaptureSourceInfo, LoopbackAudioConfig, LoopbackSourceInfo, MAX_LOOPBACK_FRAME_MS,
        MIN_LOOPBACK_FRAME_MS, MediaError, ScreenCaptureConfig, VideoDecoderBackend,
        VideoEncoderBackend,
    };

    use super::{
        DisplayServerKind, LoopbackBackendKind, LoopbackCaptureBackend, MediaPlatformInfo,
        ScreenCaptureBackend, ScreenCaptureBackendKind,
    };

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

    /// Stub Windows screen capture backend seam for DXGI / WGC integration.
    #[derive(Debug, Clone, Default)]
    pub struct WindowsScreenCaptureBackend {
        mode: WindowsCaptureMode,
        dxgi_config: DxgiDuplicationConfig,
        wgc_config: WgcConfig,
    }

    impl WindowsScreenCaptureBackend {
        /// Creates a new Windows screen capture seam.
        pub fn new(
            mode: WindowsCaptureMode,
            dxgi_config: DxgiDuplicationConfig,
            wgc_config: WgcConfig,
        ) -> Self {
            Self {
                mode,
                dxgi_config,
                wgc_config,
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
            debug!(mode = ?self.mode, "windows enumerate_sources seam invoked");
            Err(MediaError::Unimplemented("windows enumerate_sources").into())
        }

        fn begin_capture(&self, config: &ScreenCaptureConfig) -> Result<(), EmumbleError> {
            config.validate()?;
            debug!(
                mode = ?self.mode,
                source_id = %config.source_id,
                target_fps = config.target_fps,
                dxgi_auto_recover = self.dxgi_config.auto_recover_on_access_lost,
                wgc_draw_border = self.wgc_config.draw_border,
                "windows begin_capture seam invoked"
            );
            Err(MediaError::Unimplemented("windows begin_capture").into())
        }

        fn end_capture(&self) -> Result<(), EmumbleError> {
            debug!(mode = ?self.mode, "windows end_capture seam invoked");
            Err(MediaError::Unimplemented("windows end_capture").into())
        }
    }

    /// Stub Windows loopback audio capture backend seam (WASAPI loopback).
    #[derive(Debug, Clone, Default)]
    pub struct WindowsLoopbackBackend {
        config: WasapiLoopbackConfig,
    }

    impl WindowsLoopbackBackend {
        /// Creates a new Windows WASAPI loopback seam with the supplied configuration.
        pub fn new(config: WasapiLoopbackConfig) -> Self {
            Self { config }
        }

        /// Returns the configured WASAPI loopback options.
        pub fn config(&self) -> &WasapiLoopbackConfig {
            &self.config
        }
    }

    impl LoopbackCaptureBackend for WindowsLoopbackBackend {
        fn backend_kind(&self) -> LoopbackBackendKind {
            LoopbackBackendKind::WasapiLoopback
        }

        fn enumerate_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
            self.config.validate()?;
            debug!(
                follow_default = self.config.follow_default_render_device,
                "windows enumerate_loopback_sources seam invoked"
            );
            Err(MediaError::Unimplemented("windows enumerate_loopback_sources").into())
        }

        fn begin_loopback(&self, config: &LoopbackAudioConfig) -> Result<(), EmumbleError> {
            self.config.validate()?;
            config.validate()?;
            debug!(
                silence_padding_ms = self.config.silence_padding_ms,
                auto_rebind = self.config.auto_rebind_on_invalidate,
                "windows begin_loopback seam invoked"
            );
            Err(MediaError::Unimplemented("windows begin_loopback").into())
        }

        fn end_loopback(&self) -> Result<(), EmumbleError> {
            debug!("windows end_loopback seam invoked");
            Err(MediaError::Unimplemented("windows end_loopback").into())
        }
    }

    /// Returns static metadata describing Windows media backend capabilities.
    pub fn platform_media_info() -> MediaPlatformInfo {
        const SCREEN_BACKENDS: &[ScreenCaptureBackendKind] = &[
            ScreenCaptureBackendKind::DxgiDesktopDuplication,
            ScreenCaptureBackendKind::WindowsGraphicsCapture,
        ];
        const LOOPBACK_BACKENDS: &[LoopbackBackendKind] = &[LoopbackBackendKind::WasapiLoopback];
        MediaPlatformInfo {
            os: "windows",
            display_server: DisplayServerKind::WindowsDesktop,
            screen_capture_backends: SCREEN_BACKENDS,
            loopback_backends: LOOPBACK_BACKENDS,
            encoder_priority: VideoEncoderBackend::fallback_order_for_windows(),
            decoder_priority: VideoDecoderBackend::fallback_order_for_windows(),
        }
    }
}

/// Fallback media backend seam for platforms other than Linux and Windows.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub mod unsupported {
    use emumble_core::error::EmumbleError;

    use crate::traits::{
        CaptureSourceInfo, LoopbackAudioConfig, LoopbackSourceInfo, MediaError, ScreenCaptureConfig,
    };

    use super::{
        DisplayServerKind, LoopbackBackendKind, LoopbackCaptureBackend, MediaPlatformInfo,
        ScreenCaptureBackend, ScreenCaptureBackendKind,
    };

    /// Screen capture backend returning [`MediaError::BackendUnavailable`] on unsupported targets.
    #[derive(Debug, Default)]
    pub struct UnsupportedScreenCaptureBackend;

    impl ScreenCaptureBackend for UnsupportedScreenCaptureBackend {
        fn backend_kind(&self) -> ScreenCaptureBackendKind {
            ScreenCaptureBackendKind::Unsupported
        }

        fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
            Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
        }

        fn begin_capture(&self, config: &ScreenCaptureConfig) -> Result<(), EmumbleError> {
            config.validate()?;
            Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
        }

        fn end_capture(&self) -> Result<(), EmumbleError> {
            Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
        }
    }

    /// Loopback backend returning [`MediaError::BackendUnavailable`] on unsupported targets.
    #[derive(Debug, Default)]
    pub struct UnsupportedLoopbackBackend;

    impl LoopbackCaptureBackend for UnsupportedLoopbackBackend {
        fn backend_kind(&self) -> LoopbackBackendKind {
            LoopbackBackendKind::Unsupported
        }

        fn enumerate_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
            Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
        }

        fn begin_loopback(&self, config: &LoopbackAudioConfig) -> Result<(), EmumbleError> {
            config.validate()?;
            Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
        }

        fn end_loopback(&self) -> Result<(), EmumbleError> {
            Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
        }
    }

    /// Returns static metadata for unsupported operating systems.
    pub fn platform_media_info() -> MediaPlatformInfo {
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
