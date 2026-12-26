//! CPAL 0.18.2 hardware audio HAL for Linux (PipeWire/PulseAudio/ALSA) and Windows (WASAPI).
//!
//! Always constructs a fresh `cpal::default_host()` per enumeration or stream open so
//! PipeWire's internal host device vector never serves stale snapshots after hot-plug events.

mod callbacks;
mod devices;
mod stream;

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;

use crate::hal::{AudioHal, OpenedAudioStream};
use crate::platform::{AudioBackendKind, AudioPlatformInfo, current_platform_audio_info};
use crate::ring::{AudioSpscConsumer, AudioSpscProducer};
use crate::traits::{AudioDeviceInfo, AudioDirection, AudioError, AudioStreamConfig};

/// Concrete [`AudioHal`] backed by `cpal 0.18.2` on Linux and Windows.
#[derive(Debug, Default, Clone)]
pub struct CpalAudioHal {
    preferred_host: Option<cpal::HostId>,
}

impl CpalAudioHal {
    /// Creates a new `CpalAudioHal` using `cpal::default_host()` on each operation.
    pub fn new() -> Self {
        Self {
            preferred_host: None,
        }
    }

    /// Creates a `CpalAudioHal` pinned to a specific `cpal::HostId`.
    pub fn with_host_id(host_id: cpal::HostId) -> Self {
        Self {
            preferred_host: Some(host_id),
        }
    }

    fn fresh_host(&self) -> Result<cpal::Host, EmumbleError> {
        match self.preferred_host {
            Some(id) => cpal::host_from_id(id).map_err(|err| {
                AudioError::BackendUnavailable(format!("cpal host {id:?} unavailable: {err}"))
                    .into()
            }),
            None => Ok(cpal::default_host()),
        }
    }

    fn host_platform_info(&self) -> AudioPlatformInfo {
        let mut base = current_platform_audio_info();
        if let Ok(host) = self.fresh_host() {
            base.primary_backend = match host.id() {
                #[cfg(target_os = "linux")]
                cpal::HostId::PipeWire => AudioBackendKind::PipeWire,
                #[cfg(target_os = "linux")]
                cpal::HostId::PulseAudio => AudioBackendKind::PulseAudio,
                #[cfg(target_os = "linux")]
                cpal::HostId::Alsa => AudioBackendKind::Alsa,
                #[cfg(target_os = "windows")]
                cpal::HostId::Wasapi => AudioBackendKind::Wasapi,
                #[allow(unreachable_patterns)]
                _ => base.primary_backend,
            };
        }
        base
    }
}

impl AudioHal for CpalAudioHal {
    fn enumerate_devices(
        &self,
        direction: AudioDirection,
    ) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
        let host = self.fresh_host()?;
        devices::enumerate_devices(&host, direction)
    }

    fn default_device_id(&self, direction: AudioDirection) -> Result<Option<String>, EmumbleError> {
        let host = self.fresh_host()?;
        Ok(devices::default_device_id(&host, direction))
    }

    fn open_input_stream(
        &self,
        device_id: Option<&str>,
        desired: &AudioStreamConfig,
        producer: AudioSpscProducer,
        errors: Arc<Mutex<Option<String>>>,
        notify: Arc<AtomicBool>,
    ) -> Result<OpenedAudioStream, EmumbleError> {
        desired.validate()?;
        let host = self.fresh_host()?;
        let device = devices::find_device(&host, AudioDirection::Input, device_id)?;
        stream::open_input(&device, desired, producer, errors, notify)
    }

    fn open_output_stream(
        &self,
        device_id: Option<&str>,
        desired: &AudioStreamConfig,
        consumer: AudioSpscConsumer,
        errors: Arc<Mutex<Option<String>>>,
        notify: Arc<AtomicBool>,
    ) -> Result<OpenedAudioStream, EmumbleError> {
        desired.validate()?;
        let host = self.fresh_host()?;
        let device = devices::find_device(&host, AudioDirection::Output, device_id)?;
        stream::open_output(&device, desired, consumer, errors, notify)
    }

    fn platform_info(&self) -> AudioPlatformInfo {
        self.host_platform_info()
    }
}
