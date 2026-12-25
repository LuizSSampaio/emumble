pub mod config;
pub mod error;
pub mod events;
pub mod ids;
pub mod paths;
pub mod storage;
pub mod store;

pub use config::{AppConfig, CURRENT_SCHEMA_VERSION};
pub use error::{EmumbleError, Result};
pub use events::{
    AppEvent, BackendCommand, ConnectionPhase, NoopUiWaker, NoticeLevel, TrustedServerCertSummary,
    UiWaker,
};
pub use ids::{IdentityId, ServerEndpointKey, ServerId, UserKey, UserOverrideKey};
pub use paths::{AppPaths, TargetPlatform};
pub use storage::{FileSensitivity, read_optional_bytes, read_optional_string, write_atomic};
pub use store::ConfigStore;
