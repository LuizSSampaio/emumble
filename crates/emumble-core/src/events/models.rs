use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Thread-safe handle used by background async tasks to wake the UI event loop
/// whenever new [`super::AppEvent`] items are queued.
pub trait UiWaker: Send + Sync + 'static {
    fn wake(&self);
}

impl<T: UiWaker + ?Sized> UiWaker for Arc<T> {
    fn wake(&self) {
        (**self).wake();
    }
}

/// Headless no-op [`UiWaker`] for tests and non-GUI harnesses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoopUiWaker;

impl UiWaker for NoopUiWaker {
    fn wake(&self) {}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionPhase {
    #[default]
    Disconnected,
    Connecting,
    TofuPromptRequired,
    Connected,
    Reconnecting,
    Disconnecting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    #[default]
    Info,
    Warning,
    Error,
}

/// Lightweight TOFU certificate presentation DTO shared across protocol/UI boundaries
/// without coupling `emumble-core::events` to persistence storage internals.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedServerCertSummary {
    pub sha256_hex: String,
    #[serde(default)]
    pub sha1_hex: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub issuer: Option<String>,
    #[serde(default)]
    pub valid_from: Option<String>,
    #[serde(default)]
    pub valid_until: Option<String>,
}
