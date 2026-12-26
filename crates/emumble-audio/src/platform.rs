//! Platform-specific audio backend seams isolated behind `target_os` gates.
//!
//! Concrete PipeWire, PulseAudio, ALSA, and WASAPI implementations will land in Phase 3
//! inside `platform::linux` and `platform::windows` without changing the public
//! [`AudioCaptureBackend`] or [`AudioPlaybackBackend`] traits.

use emumble_core::error::EmumbleError;

use crate::traits::{AudioDeviceInfo, AudioStreamConfig};

/// CPAL-based cross-platform audio HAL (PipeWire/PulseAudio/ALSA on Linux, WASAPI on Windows).
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub mod cpal_hal;
/// Linux audio backend seam (PipeWire -> PulseAudio -> ALSA priority).
#[cfg(target_os = "linux")]
pub mod linux;
/// Fallback audio backend seam for platforms other than Linux and Windows.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub mod unsupported;
/// Windows audio backend seam (WASAPI).
#[cfg(target_os = "windows")]
pub mod windows;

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
