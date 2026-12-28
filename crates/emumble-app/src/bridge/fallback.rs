//! In-memory fallback storage used when `LiveServices` runs without a `ConfigStore`.

use emumble_core::AppConfig;
use emumble_core::config::{ColorScheme, ServerBookmark};

#[derive(Debug, Default)]
pub(super) struct FallbackState {
    pub bookmarks: Vec<ServerBookmark>,
    pub settings: AppConfig,
    pub color_schemes: Vec<ColorScheme>,
}
