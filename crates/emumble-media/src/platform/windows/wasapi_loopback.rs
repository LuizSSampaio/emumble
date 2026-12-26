//! Windows WASAPI loopback audio capture HAL.

#[cfg(target_os = "windows")]
mod capture;
#[cfg(target_os = "windows")]
mod notify;
#[cfg(target_os = "windows")]
mod stream;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use crate::hal::{ActiveLoopbackSession, LoopbackHal, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::LoopbackBackendKind;
use crate::platform::windows::WasapiLoopbackConfig;
use crate::traits::{LoopbackAudioConfig, LoopbackSourceInfo};

/// WASAPI loopback [`LoopbackHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct WasapiLoopbackHal {
    config: WasapiLoopbackConfig,
}

impl WasapiLoopbackHal {
    /// Creates a new WASAPI loopback HAL.
    pub fn new(config: WasapiLoopbackConfig) -> Self {
        Self { config }
    }

    /// Returns the WASAPI loopback configuration.
    pub fn config(&self) -> &WasapiLoopbackConfig {
        &self.config
    }
}

impl LoopbackHal for WasapiLoopbackHal {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::WasapiLoopback
    }

    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        self.config.validate()?;
        capture::enumerate_wasapi_render_sources()
    }

    fn start_session(
        &self,
        config: &LoopbackAudioConfig,
        raw_tx: mpsc::Sender<RawLoopbackChunk>,
        event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
        self.config.validate()?;
        config.validate()?;
        capture::start_wasapi_session(self.config, config, raw_tx, event_tx)
    }
}
