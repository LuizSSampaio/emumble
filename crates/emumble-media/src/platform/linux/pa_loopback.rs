//! Linux PulseAudio `.monitor` loopback capture HAL (`libpulse-binding 2.30`).

mod capture;
mod devices;
mod stream;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use crate::hal::{ActiveLoopbackSession, LoopbackHal, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::LoopbackBackendKind;
use crate::platform::linux::LinuxLoopbackBackendConfig;
use crate::traits::{LoopbackAudioConfig, LoopbackSourceInfo};

/// PulseAudio monitor [`LoopbackHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct PulseAudioLoopbackHal {
    config: LinuxLoopbackBackendConfig,
}

impl PulseAudioLoopbackHal {
    /// Creates a new PulseAudio loopback HAL with the supplied configuration.
    pub fn new(config: LinuxLoopbackBackendConfig) -> Self {
        Self { config }
    }

    /// Returns the Linux loopback backend configuration.
    pub fn config(&self) -> &LinuxLoopbackBackendConfig {
        &self.config
    }
}

impl LoopbackHal for PulseAudioLoopbackHal {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::PulseAudioMonitor
    }

    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        devices::enumerate_pa_monitor_sources()
    }

    fn start_session(
        &self,
        config: &LoopbackAudioConfig,
        raw_tx: mpsc::Sender<RawLoopbackChunk>,
        event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
        config.validate()?;
        capture::start_pulseaudio_session(&self.config, config, raw_tx, event_tx)
    }
}
