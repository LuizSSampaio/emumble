//! Platform-specific audio backend seams isolated behind `target_os` gates.
//!
//! Concrete PipeWire, PulseAudio, ALSA, and WASAPI implementations will land in Phase 3
//! inside `platform::linux` and `platform::windows` without changing the public
//! [`AudioCaptureBackend`] or [`AudioPlaybackBackend`] traits.

use emumble_core::error::EmumbleError;

use crate::traits::{AudioDeviceInfo, AudioStreamConfig};

/// Identifies a platform audio backend technology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioBackendKind {
    PipeWire,
    PulseAudio,
    Alsa,
    Wasapi,
    Unsupported,
}

/// Static capability descriptor for the current target's audio backend stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioPlatformInfo {
    pub os: &'static str,
    pub primary_backend: AudioBackendKind,
    pub fallback_backends: &'static [AudioBackendKind],
    pub supports_hotplug: bool,
    pub supports_aec_render_reference: bool,
}

/// Low-level platform boundary for voice input capture.
pub trait AudioCaptureBackend: Send + Sync {
    /// Returns the backend technology represented by this implementation.
    fn backend_kind(&self) -> AudioBackendKind;

    /// Enumerates non-monitor audio input devices.
    fn enumerate_input_devices(&self) -> Result<Vec<AudioDeviceInfo>, EmumbleError>;

    /// Opens an input capture stream with the supplied configuration.
    fn open_capture(&self, config: &AudioStreamConfig) -> Result<(), EmumbleError>;

    /// Closes any active input capture stream.
    fn close_capture(&self) -> Result<(), EmumbleError>;
}

/// Low-level platform boundary for voice output playback.
pub trait AudioPlaybackBackend: Send + Sync {
    /// Returns the backend technology represented by this implementation.
    fn backend_kind(&self) -> AudioBackendKind;

    /// Enumerates audio output devices.
    fn enumerate_output_devices(&self) -> Result<Vec<AudioDeviceInfo>, EmumbleError>;

    /// Opens an output playback stream with the supplied configuration.
    fn open_playback(&self, config: &AudioStreamConfig) -> Result<(), EmumbleError>;

    /// Closes any active output playback stream.
    fn close_playback(&self) -> Result<(), EmumbleError>;
}

/// Returns the static audio backend metadata for the current compiled target OS.
pub fn current_platform_audio_info() -> AudioPlatformInfo {
    #[cfg(target_os = "linux")]
    {
        linux::platform_audio_info()
    }
    #[cfg(target_os = "windows")]
    {
        windows::platform_audio_info()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        unsupported::platform_audio_info()
    }
}

/// Linux audio backend seam (PipeWire -> PulseAudio -> ALSA priority).
#[cfg(target_os = "linux")]
pub mod linux {
    use emumble_core::error::EmumbleError;
    use tracing::debug;

    use crate::traits::{AudioDeviceInfo, AudioError, AudioStreamConfig};

    use super::{AudioBackendKind, AudioCaptureBackend, AudioPlatformInfo, AudioPlaybackBackend};

    /// Supported Linux audio APIs in preference order.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub enum LinuxAudioApi {
        #[default]
        PipeWire,
        PulseAudio,
        Alsa,
    }

    impl LinuxAudioApi {
        /// Ordered Linux audio API fallback chain.
        pub const PRIORITY_ORDER: &'static [Self] = &[Self::PipeWire, Self::PulseAudio, Self::Alsa];

        /// Maps this Linux API to its cross-platform backend kind.
        pub const fn as_backend_kind(self) -> AudioBackendKind {
            match self {
                Self::PipeWire => AudioBackendKind::PipeWire,
                Self::PulseAudio => AudioBackendKind::PulseAudio,
                Self::Alsa => AudioBackendKind::Alsa,
            }
        }
    }

    /// Configuration options for the Linux audio backend seam.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct LinuxAudioBackendConfig {
        pub preferred_api: LinuxAudioApi,
        pub allow_fallback: bool,
        pub app_name: String,
        pub node_latency_frames: u32,
    }

    impl Default for LinuxAudioBackendConfig {
        fn default() -> Self {
            Self {
                preferred_api: LinuxAudioApi::PipeWire,
                allow_fallback: true,
                app_name: "emumble".to_owned(),
                node_latency_frames: 480,
            }
        }
    }

    impl LinuxAudioBackendConfig {
        /// Validates the Linux backend configuration.
        pub fn validate(&self) -> Result<(), AudioError> {
            if self.app_name.trim().is_empty() || self.app_name.chars().any(char::is_control) {
                return Err(AudioError::InvalidParameter(
                    "linux audio app_name must be non-empty and free of control characters"
                        .to_owned(),
                ));
            }
            if self.node_latency_frames == 0 {
                return Err(AudioError::InvalidParameter(
                    "linux audio node_latency_frames must be > 0".to_owned(),
                ));
            }
            Ok(())
        }
    }

    /// Stub Linux audio backend prepared for PipeWire / PulseAudio / ALSA integration.
    #[derive(Debug, Clone, Default)]
    pub struct LinuxAudioBackend {
        config: LinuxAudioBackendConfig,
    }

    impl LinuxAudioBackend {
        /// Creates a new Linux audio backend seam with the given configuration.
        pub fn new(config: LinuxAudioBackendConfig) -> Self {
            Self { config }
        }

        /// Returns the configured Linux audio backend options.
        pub fn config(&self) -> &LinuxAudioBackendConfig {
            &self.config
        }
    }

    impl AudioCaptureBackend for LinuxAudioBackend {
        fn backend_kind(&self) -> AudioBackendKind {
            self.config.preferred_api.as_backend_kind()
        }

        fn enumerate_input_devices(&self) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
            self.config.validate()?;
            debug!(
                api = ?self.config.preferred_api,
                "linux audio enumerate_input_devices seam invoked"
            );
            Err(AudioError::Unimplemented("linux enumerate_input_devices").into())
        }

        fn open_capture(&self, config: &AudioStreamConfig) -> Result<(), EmumbleError> {
            self.config.validate()?;
            config.validate()?;
            debug!(
                api = ?self.config.preferred_api,
                sample_rate_hz = config.sample_rate_hz,
                channels = config.channels,
                "linux audio open_capture seam invoked"
            );
            Err(AudioError::Unimplemented("linux open_capture").into())
        }

        fn close_capture(&self) -> Result<(), EmumbleError> {
            debug!(
                api = ?self.config.preferred_api,
                "linux audio close_capture seam invoked"
            );
            Err(AudioError::Unimplemented("linux close_capture").into())
        }
    }

    impl AudioPlaybackBackend for LinuxAudioBackend {
        fn backend_kind(&self) -> AudioBackendKind {
            self.config.preferred_api.as_backend_kind()
        }

        fn enumerate_output_devices(&self) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
            self.config.validate()?;
            debug!(
                api = ?self.config.preferred_api,
                "linux audio enumerate_output_devices seam invoked"
            );
            Err(AudioError::Unimplemented("linux enumerate_output_devices").into())
        }

        fn open_playback(&self, config: &AudioStreamConfig) -> Result<(), EmumbleError> {
            self.config.validate()?;
            config.validate()?;
            debug!(
                api = ?self.config.preferred_api,
                sample_rate_hz = config.sample_rate_hz,
                channels = config.channels,
                "linux audio open_playback seam invoked"
            );
            Err(AudioError::Unimplemented("linux open_playback").into())
        }

        fn close_playback(&self) -> Result<(), EmumbleError> {
            debug!(
                api = ?self.config.preferred_api,
                "linux audio close_playback seam invoked"
            );
            Err(AudioError::Unimplemented("linux close_playback").into())
        }
    }

    /// Returns static metadata describing Linux audio backend capabilities.
    pub fn platform_audio_info() -> AudioPlatformInfo {
        const FALLBACKS: &[AudioBackendKind] =
            &[AudioBackendKind::PulseAudio, AudioBackendKind::Alsa];
        AudioPlatformInfo {
            os: "linux",
            primary_backend: AudioBackendKind::PipeWire,
            fallback_backends: FALLBACKS,
            supports_hotplug: true,
            supports_aec_render_reference: true,
        }
    }
}

/// Windows audio backend seam (WASAPI).
#[cfg(target_os = "windows")]
pub mod windows {
    use emumble_core::error::EmumbleError;
    use tracing::debug;

    use crate::traits::{AudioDeviceInfo, AudioError, AudioStreamConfig};

    use super::{AudioBackendKind, AudioCaptureBackend, AudioPlatformInfo, AudioPlaybackBackend};

    /// WASAPI client sharing and buffering mode.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub enum WasapiShareMode {
        #[default]
        SharedEventDriven,
        SharedPolling,
        Exclusive,
    }

    /// Configuration options for the Windows WASAPI audio backend seam.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct WasapiBackendConfig {
        pub share_mode: WasapiShareMode,
        pub auto_convert_pcm: bool,
        pub buffer_duration_ms: u32,
    }

    impl Default for WasapiBackendConfig {
        fn default() -> Self {
            Self {
                share_mode: WasapiShareMode::SharedEventDriven,
                auto_convert_pcm: true,
                buffer_duration_ms: 10,
            }
        }
    }

    impl WasapiBackendConfig {
        /// Validates the WASAPI backend configuration.
        pub fn validate(&self) -> Result<(), AudioError> {
            if !(1..=1_000).contains(&self.buffer_duration_ms) {
                return Err(AudioError::InvalidParameter(format!(
                    "wasapi buffer_duration_ms {} must be within 1..=1000",
                    self.buffer_duration_ms
                )));
            }
            Ok(())
        }
    }

    /// Stub Windows audio backend prepared for WASAPI integration.
    #[derive(Debug, Clone, Default)]
    pub struct WasapiAudioBackend {
        config: WasapiBackendConfig,
    }

    impl WasapiAudioBackend {
        /// Creates a new Windows WASAPI backend seam with the given configuration.
        pub fn new(config: WasapiBackendConfig) -> Self {
            Self { config }
        }

        /// Returns the configured WASAPI backend options.
        pub fn config(&self) -> &WasapiBackendConfig {
            &self.config
        }
    }

    impl AudioCaptureBackend for WasapiAudioBackend {
        fn backend_kind(&self) -> AudioBackendKind {
            AudioBackendKind::Wasapi
        }

        fn enumerate_input_devices(&self) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
            self.config.validate()?;
            debug!(
                share_mode = ?self.config.share_mode,
                "wasapi enumerate_input_devices seam invoked"
            );
            Err(AudioError::Unimplemented("wasapi enumerate_input_devices").into())
        }

        fn open_capture(&self, config: &AudioStreamConfig) -> Result<(), EmumbleError> {
            self.config.validate()?;
            config.validate()?;
            debug!(
                share_mode = ?self.config.share_mode,
                sample_rate_hz = config.sample_rate_hz,
                channels = config.channels,
                "wasapi open_capture seam invoked"
            );
            Err(AudioError::Unimplemented("wasapi open_capture").into())
        }

        fn close_capture(&self) -> Result<(), EmumbleError> {
            debug!(
                share_mode = ?self.config.share_mode,
                "wasapi close_capture seam invoked"
            );
            Err(AudioError::Unimplemented("wasapi close_capture").into())
        }
    }

    impl AudioPlaybackBackend for WasapiAudioBackend {
        fn backend_kind(&self) -> AudioBackendKind {
            AudioBackendKind::Wasapi
        }

        fn enumerate_output_devices(&self) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
            self.config.validate()?;
            debug!(
                share_mode = ?self.config.share_mode,
                "wasapi enumerate_output_devices seam invoked"
            );
            Err(AudioError::Unimplemented("wasapi enumerate_output_devices").into())
        }

        fn open_playback(&self, config: &AudioStreamConfig) -> Result<(), EmumbleError> {
            self.config.validate()?;
            config.validate()?;
            debug!(
                share_mode = ?self.config.share_mode,
                sample_rate_hz = config.sample_rate_hz,
                channels = config.channels,
                "wasapi open_playback seam invoked"
            );
            Err(AudioError::Unimplemented("wasapi open_playback").into())
        }

        fn close_playback(&self) -> Result<(), EmumbleError> {
            debug!(
                share_mode = ?self.config.share_mode,
                "wasapi close_playback seam invoked"
            );
            Err(AudioError::Unimplemented("wasapi close_playback").into())
        }
    }

    /// Returns static metadata describing Windows audio backend capabilities.
    pub fn platform_audio_info() -> AudioPlatformInfo {
        AudioPlatformInfo {
            os: "windows",
            primary_backend: AudioBackendKind::Wasapi,
            fallback_backends: &[],
            supports_hotplug: true,
            supports_aec_render_reference: true,
        }
    }
}

/// Fallback audio backend seam for platforms other than Linux and Windows.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub mod unsupported {
    use emumble_core::error::EmumbleError;

    use crate::traits::{AudioDeviceInfo, AudioError, AudioStreamConfig};

    use super::{AudioBackendKind, AudioCaptureBackend, AudioPlatformInfo, AudioPlaybackBackend};

    /// Audio backend returning [`AudioError::BackendUnavailable`] on unsupported targets.
    #[derive(Debug, Default)]
    pub struct UnsupportedAudioBackend;

    impl AudioCaptureBackend for UnsupportedAudioBackend {
        fn backend_kind(&self) -> AudioBackendKind {
            AudioBackendKind::Unsupported
        }

        fn enumerate_input_devices(&self) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
            Err(AudioError::BackendUnavailable("unsupported platform".to_owned()).into())
        }

        fn open_capture(&self, config: &AudioStreamConfig) -> Result<(), EmumbleError> {
            config.validate()?;
            Err(AudioError::BackendUnavailable("unsupported platform".to_owned()).into())
        }

        fn close_capture(&self) -> Result<(), EmumbleError> {
            Err(AudioError::BackendUnavailable("unsupported platform".to_owned()).into())
        }
    }

    impl AudioPlaybackBackend for UnsupportedAudioBackend {
        fn backend_kind(&self) -> AudioBackendKind {
            AudioBackendKind::Unsupported
        }

        fn enumerate_output_devices(&self) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
            Err(AudioError::BackendUnavailable("unsupported platform".to_owned()).into())
        }

        fn open_playback(&self, config: &AudioStreamConfig) -> Result<(), EmumbleError> {
            config.validate()?;
            Err(AudioError::BackendUnavailable("unsupported platform".to_owned()).into())
        }

        fn close_playback(&self) -> Result<(), EmumbleError> {
            Err(AudioError::BackendUnavailable("unsupported platform".to_owned()).into())
        }
    }

    /// Returns static metadata for unsupported operating systems.
    pub fn platform_audio_info() -> AudioPlatformInfo {
        AudioPlatformInfo {
            os: std::env::consts::OS,
            primary_backend: AudioBackendKind::Unsupported,
            fallback_backends: &[],
            supports_hotplug: false,
            supports_aec_render_reference: false,
        }
    }
}
