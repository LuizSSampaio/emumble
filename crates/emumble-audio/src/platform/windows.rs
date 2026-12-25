//! Windows audio backend seam (WASAPI).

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
