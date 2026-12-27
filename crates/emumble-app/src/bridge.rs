//! Non-blocking, bounded async-to-UI bridge connecting a background `tokio` runtime to `rune`.

use std::error::Error;
use std::fmt;
use std::time::Duration;

mod audio_ops;
mod bookmark_ops;
mod capture_ops;
mod fallback;
mod handle;
mod handler;
mod identity_access;
mod identity_ops;
mod identity_remove;
mod live_forwarder;
mod live_handler;
mod live_ops;
mod runtime;
mod settings_ops;
mod update_ops;
mod vdo_ops;
mod waker;

pub use handle::BridgeHandle;
pub use handler::{BackendHandler, CoordinatorControl, DefaultBackendHandler};
pub use live_handler::LiveBackendHandler;
pub use runtime::UiBridge;
pub use waker::{AppHandleWaker, EventEmitter, RuneWaker};

/// Default bounded capacity of the UI -> backend command queue.
pub const DEFAULT_COMMAND_CAPACITY: usize = 64;

/// Default bounded capacity of the backend -> UI event queue.
pub const DEFAULT_EVENT_CAPACITY: usize = 256;

/// Default total timeout budget applied during [`UiBridge::shutdown`].
pub const DEFAULT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// Errors returned by [`UiBridge`] startup and [`BridgeHandle::send_command`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeError {
    /// Failed to validate bridge configuration or build the background `tokio` runtime.
    RuntimeInit(String),
    /// The bounded command queue is full; the UI thread did not block.
    QueueFull,
    /// The backend coordinator has shut down or stopped accepting commands.
    Closed,
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RuntimeInit(msg) => write!(f, "failed to initialize backend runtime: {msg}"),
            Self::QueueFull => f.write_str("backend command queue is full"),
            Self::Closed => f.write_str("backend bridge is closed"),
        }
    }
}

impl Error for BridgeError {}

/// Configuration parameters for [`UiBridge`].
#[derive(Clone, Debug)]
pub struct BridgeConfig {
    pub command_capacity: usize,
    pub event_capacity: usize,
    pub shutdown_timeout: Duration,
    pub worker_threads: Option<usize>,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            command_capacity: DEFAULT_COMMAND_CAPACITY,
            event_capacity: DEFAULT_EVENT_CAPACITY,
            shutdown_timeout: DEFAULT_SHUTDOWN_TIMEOUT,
            worker_threads: None,
        }
    }
}
