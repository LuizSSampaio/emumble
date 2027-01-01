use serde::{Deserialize, Serialize};

use super::color_schemes::validate_theme_id;
use crate::config::validation::validate_optional_control_free_text;
use crate::error::{EmumbleError, Result};

/// UI color theme preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiTheme {
    #[default]
    Dark,
    Light,
    System,
}

/// UI layout spacing density preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiDensity {
    Compact,
    #[default]
    Standard,
}

/// Persisted interface appearance, shortcut, notification, and tray preferences.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawUiSettings")]
pub struct UiSettings {
    #[serde(default)]
    pub theme: UiTheme,
    /// Selected custom color scheme id; `None` uses the built-in palette.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<String>,
    #[serde(default)]
    pub density: UiDensity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mute_shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deafen_shortcut: Option<String>,
    #[serde(default)]
    pub minimize_to_tray_on_close: bool,
    /// Opt-in automatic update checks against GitHub Releases (disabled by default).
    #[serde(default)]
    pub auto_update: bool,
    /// Collect incoming notifications in the notification center (enabled by default).
    #[serde(default)]
    pub notifications_enabled: bool,
    /// Show newly arriving notifications as toast popups (enabled by default).
    #[serde(default)]
    pub toast_notifications: bool,
    /// Debug/advanced: show the read-only Mumble session summary card (hidden by default).
    #[serde(default)]
    pub show_mumble_session_summary: bool,
    /// Debug/advanced: show the live Audio & Voice diagnostics panel (hidden by default).
    #[serde(default)]
    pub show_audio_voice_panel: bool,
    /// Debug/advanced: show the Screen Share & Stream VDO.ninja debug panel (hidden by default).
    #[serde(default)]
    pub show_vdo_debug_panel: bool,
    /// Show advanced screen sharing controls and technical diagnostics (hidden by default).
    #[serde(default)]
    pub show_advanced_screen_share: bool,
    /// Whether the first-use setup wizard has been completed or skipped.
    #[serde(default)]
    pub setup_wizard_completed: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: UiTheme::default(),
            color_scheme: None,
            density: UiDensity::default(),
            mute_shortcut: None,
            deafen_shortcut: None,
            minimize_to_tray_on_close: false,
            auto_update: false,
            notifications_enabled: true,
            toast_notifications: true,
            show_mumble_session_summary: false,
            show_audio_voice_panel: false,
            show_vdo_debug_panel: false,
            show_advanced_screen_share: false,
            setup_wizard_completed: false,
        }
    }
}

#[derive(Deserialize)]
#[serde(default)]
struct RawUiSettings {
    theme: UiTheme,
    #[serde(alias = "custom_theme")]
    color_scheme: Option<String>,
    density: UiDensity,
    mute_shortcut: Option<String>,
    deafen_shortcut: Option<String>,
    minimize_to_tray_on_close: bool,
    auto_update: bool,
    notifications_enabled: bool,
    toast_notifications: bool,
    show_mumble_session_summary: bool,
    show_audio_voice_panel: bool,
    show_vdo_debug_panel: bool,
    show_advanced_screen_share: bool,
    setup_wizard_completed: Option<bool>,
}

impl Default for RawUiSettings {
    fn default() -> Self {
        Self {
            theme: UiTheme::default(),
            color_scheme: None,
            density: UiDensity::default(),
            mute_shortcut: None,
            deafen_shortcut: None,
            minimize_to_tray_on_close: false,
            auto_update: false,
            notifications_enabled: true,
            toast_notifications: true,
            show_mumble_session_summary: false,
            show_audio_voice_panel: false,
            show_vdo_debug_panel: false,
            show_advanced_screen_share: false,
            setup_wizard_completed: None,
        }
    }
}

impl TryFrom<RawUiSettings> for UiSettings {
    type Error = EmumbleError;

    fn try_from(raw: RawUiSettings) -> Result<Self> {
        let settings = Self {
            theme: raw.theme,
            color_scheme: raw.color_scheme,
            density: raw.density,
            mute_shortcut: raw.mute_shortcut,
            deafen_shortcut: raw.deafen_shortcut,
            minimize_to_tray_on_close: raw.minimize_to_tray_on_close,
            auto_update: raw.auto_update,
            notifications_enabled: raw.notifications_enabled,
            toast_notifications: raw.toast_notifications,
            show_mumble_session_summary: raw.show_mumble_session_summary,
            show_audio_voice_panel: raw.show_audio_voice_panel,
            show_vdo_debug_panel: raw.show_vdo_debug_panel,
            show_advanced_screen_share: raw.show_advanced_screen_share,
            // Older configs predate the wizard and are already set up.
            setup_wizard_completed: raw.setup_wizard_completed.unwrap_or(true),
        };
        settings.validate()?;
        Ok(settings)
    }
}

impl UiSettings {
    pub fn validate(&self) -> Result<()> {
        validate_optional_control_free_text("mute_shortcut", self.mute_shortcut.as_deref())?;
        validate_optional_control_free_text("deafen_shortcut", self.deafen_shortcut.as_deref())?;
        if let Some(id) = self.color_scheme.as_deref() {
            validate_theme_id(id)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
