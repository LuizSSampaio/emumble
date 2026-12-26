//! Linux PipeWire sink `.monitor` loopback capture HAL and self-echo exclusion strategy.
//!
//! ## PipeWire Self-Echo Exclusion Note
//!
//! PipeWire sink `.monitor` capture (`stream.capture.sink = "true"`) captures the **post-mix**
//! output of the target sink regardless of client filter properties. To prevent Mumble voice
//! playback from echoing back into desktop audio loopback:
//! 1. `emumble-audio` tags its playback nodes with `application.name = "emumble"` and
//!    `media.role = "Communication"`.
//! 2. When [`LinuxLoopbackBackendConfig::exclude_emumble_node`] is enabled, callers should either
//!    route `emumble` playback to a dedicated virtual null-sink / bypass sink via WirePlumber
//!    policy or invoke a ducking/corking hook using [`LoopbackExclusionStrategy`].
//! 3. Local loopback capture is never fed into `emumble-audio`'s `AuxiliaryAudioTrack` speaker
//!    playback path.

mod devices;
mod format;
mod stream;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use crate::hal::{ActiveLoopbackSession, LoopbackHal, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::LoopbackBackendKind;
use crate::platform::linux::LinuxLoopbackBackendConfig;
use crate::traits::{LoopbackAudioConfig, LoopbackSourceInfo};

/// PipeWire playback stream property convention used by `emumble-audio` for isolation/ducking.
pub const EMUMBLE_PLAYBACK_APP_NAME: &str = "emumble";
/// PipeWire media role convention used by `emumble-audio` voice playback streams.
pub const EMUMBLE_PLAYBACK_MEDIA_ROLE: &str = "Communication";

/// Strategy describing how `emumble`'s own voice output is isolated from `.monitor` loopback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopbackExclusionStrategy {
    /// Route `emumble` playback (`application.name = "emumble"`, `media.role = "Communication"`)
    /// to a dedicated virtual null-sink / non-captured output while capturing the shared sink.
    VirtualNullSinkRouting {
        application_name: &'static str,
        media_role: &'static str,
    },
    /// Self-echo exclusion disabled (captures full post-mix sink output).
    Disabled,
}

/// Notification hook invoked when a PipeWire `.monitor` loopback starts and self-echo exclusion
/// is requested.
pub type LoopbackExclusionHook = Box<dyn Fn(&LoopbackExclusionStrategy) + Send + Sync>;

/// PipeWire monitor [`LoopbackHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct PipeWireLoopbackHal {
    config: LinuxLoopbackBackendConfig,
}

impl PipeWireLoopbackHal {
    /// Creates a new PipeWire loopback HAL with the supplied configuration.
    pub fn new(config: LinuxLoopbackBackendConfig) -> Self {
        Self { config }
    }

    /// Returns the Linux loopback backend configuration.
    pub fn config(&self) -> &LinuxLoopbackBackendConfig {
        &self.config
    }

    /// Returns the self-echo exclusion strategy derived from `exclude_emumble_node`.
    pub fn exclusion_strategy(&self) -> LoopbackExclusionStrategy {
        if self.config.exclude_emumble_node {
            LoopbackExclusionStrategy::VirtualNullSinkRouting {
                application_name: EMUMBLE_PLAYBACK_APP_NAME,
                media_role: EMUMBLE_PLAYBACK_MEDIA_ROLE,
            }
        } else {
            LoopbackExclusionStrategy::Disabled
        }
    }

    /// Returns an accurate human-readable note on `.monitor` post-mix capture behavior.
    pub fn exclusion_note(&self) -> &'static str {
        "PipeWire stream.capture.sink captures post-mix sink output; isolate emumble playback (application.name=emumble, media.role=Communication) via virtual null-sink routing or ducking"
    }
}

impl LoopbackHal for PipeWireLoopbackHal {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::PipeWireMonitor
    }

    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        devices::enumerate_pipewire_sinks()
    }

    fn start_session(
        &self,
        config: &LoopbackAudioConfig,
        raw_tx: mpsc::Sender<RawLoopbackChunk>,
        event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
        config.validate()?;
        stream::start_pipewire_session(&self.config, config, raw_tx, event_tx)
    }
}
