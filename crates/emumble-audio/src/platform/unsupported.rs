//! Fallback audio backend seam for platforms other than Linux and Windows.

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
