//! Platform audio backend metadata and `target_os`-gated CPAL hardware HAL.

/// CPAL-based cross-platform audio HAL (PipeWire/PulseAudio/ALSA on Linux, WASAPI on Windows).
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub mod cpal_hal;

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

/// Returns the static audio backend metadata for the current compiled target OS.
pub fn current_platform_audio_info() -> AudioPlatformInfo {
    #[cfg(target_os = "linux")]
    {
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
    #[cfg(target_os = "windows")]
    {
        AudioPlatformInfo {
            os: "windows",
            primary_backend: AudioBackendKind::Wasapi,
            fallback_backends: &[],
            supports_hotplug: true,
            supports_aec_render_reference: true,
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        AudioPlatformInfo {
            os: std::env::consts::OS,
            primary_backend: AudioBackendKind::Unsupported,
            fallback_backends: &[],
            supports_hotplug: false,
            supports_aec_render_reference: false,
        }
    }
}
