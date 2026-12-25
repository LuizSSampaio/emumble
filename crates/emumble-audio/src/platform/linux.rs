//! Linux audio backend seam (PipeWire -> PulseAudio -> ALSA priority).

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
                "linux audio app_name must be non-empty and free of control characters".to_owned(),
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
    const FALLBACKS: &[AudioBackendKind] = &[AudioBackendKind::PulseAudio, AudioBackendKind::Alsa];
    AudioPlatformInfo {
        os: "linux",
        primary_backend: AudioBackendKind::PipeWire,
        fallback_backends: FALLBACKS,
        supports_hotplug: true,
        supports_aec_render_reference: true,
    }
}
