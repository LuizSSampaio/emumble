//! Hardware Abstraction Layer (HAL) traits for OS audio I/O and deterministic mocking.

use std::fmt;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;

use crate::platform::{AudioPlatformInfo, current_platform_audio_info};
use crate::ring::{AudioSpscConsumer, AudioSpscProducer};
use crate::traits::{AudioDeviceInfo, AudioDirection, AudioError, AudioStreamConfig};

/// Opaque handle representing a live, started OS or mock audio stream.
///
/// Dropping the handle stops and closes the underlying stream cleanly.
pub trait ActiveAudioStream: Send {}

/// Result of opening a hardware or mock audio stream.
pub struct OpenedAudioStream {
    pub negotiated_config: AudioStreamConfig,
    pub device_id: String,
    pub device_name: String,
    handle: Box<dyn ActiveAudioStream>,
}

impl OpenedAudioStream {
    /// Wraps a started stream handle along with its negotiated format and identity.
    pub fn new(
        negotiated_config: AudioStreamConfig,
        device_id: String,
        device_name: String,
        handle: Box<dyn ActiveAudioStream>,
    ) -> Self {
        Self {
            negotiated_config,
            device_id,
            device_name,
            handle,
        }
    }

    /// Consumes the internal stream handle reference check (used to keep clippy clean).
    pub fn device_label(&self) -> &str {
        let _ = &self.handle;
        &self.device_name
    }
}

impl fmt::Debug for OpenedAudioStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenedAudioStream")
            .field("negotiated_config", &self.negotiated_config)
            .field("device_id", &self.device_id)
            .field("device_name", &self.device_name)
            .finish_non_exhaustive()
    }
}

/// Cross-platform audio Hardware Abstraction Layer.
///
/// Implementations include `CpalAudioHal` (Linux/Windows) and `MockAudioHal` (headless tests).
pub trait AudioHal: Send + Sync {
    /// Enumerates audio devices for `direction` using a fresh host snapshot.
    fn enumerate_devices(
        &self,
        direction: AudioDirection,
    ) -> Result<Vec<AudioDeviceInfo>, EmumbleError>;

    /// Returns the system default device ID for `direction`, if one exists.
    fn default_device_id(&self, direction: AudioDirection) -> Result<Option<String>, EmumbleError>;

    /// Opens and starts an input stream pushing samples into `producer`.
    ///
    /// Stream errors and `DeviceChanged` events set `notify` (`true`) and optionally store a
    /// non-blocking diagnostic message in `errors` using `try_lock()`.
    fn open_input_stream(
        &self,
        device_id: Option<&str>,
        desired: &AudioStreamConfig,
        producer: AudioSpscProducer,
        errors: Arc<Mutex<Option<String>>>,
        notify: Arc<AtomicBool>,
    ) -> Result<OpenedAudioStream, EmumbleError>;

    /// Opens and starts an output stream pulling samples from `consumer`.
    ///
    /// Stream errors and `DeviceChanged` events set `notify` (`true`) and optionally store a
    /// non-blocking diagnostic message in `errors` using `try_lock()`.
    fn open_output_stream(
        &self,
        device_id: Option<&str>,
        desired: &AudioStreamConfig,
        consumer: AudioSpscConsumer,
        errors: Arc<Mutex<Option<String>>>,
        notify: Arc<AtomicBool>,
    ) -> Result<OpenedAudioStream, EmumbleError>;

    /// Returns platform capability metadata for this HAL.
    fn platform_info(&self) -> AudioPlatformInfo {
        current_platform_audio_info()
    }
}

/// Constructs the default OS audio HAL for the current target platform.
pub fn default_platform_hal() -> Result<Arc<dyn AudioHal>, EmumbleError> {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        Ok(Arc::new(crate::platform::cpal_hal::CpalAudioHal::new()))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Err(AudioError::BackendUnavailable("unsupported audio HAL platform".to_owned()).into())
    }
}

/// Shared helper to ensure `AudioError` import stays used across all targets.
#[allow(dead_code)]
pub(crate) fn hal_unavailable_err(msg: impl Into<String>) -> EmumbleError {
    AudioError::BackendUnavailable(msg.into()).into()
}
