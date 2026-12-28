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
mod tests {
    use super::*;

    #[test]
    fn defaults_roundtrip_partial_and_validation() {
        let def = UiSettings::default();
        assert_eq!(def.theme, UiTheme::Dark);
        assert_eq!(def.density, UiDensity::Standard);
        assert_eq!(def.mute_shortcut, None);
        assert_eq!(def.deafen_shortcut, None);
        assert!(!def.minimize_to_tray_on_close);
        assert!(!def.auto_update);
        assert!(def.notifications_enabled);
        assert!(def.toast_notifications);
        assert!(!def.show_mumble_session_summary);
        assert!(!def.show_audio_voice_panel);
        assert!(!def.show_vdo_debug_panel);
        assert!(!def.setup_wizard_completed);
        def.validate().expect("default ui valid");

        let full = UiSettings {
            theme: UiTheme::System,
            color_scheme: Some("ocean".to_owned()),
            density: UiDensity::Compact,
            mute_shortcut: Some("Ctrl+M".to_owned()),
            deafen_shortcut: Some("Ctrl+D".to_owned()),
            minimize_to_tray_on_close: true,
            auto_update: true,
            notifications_enabled: false,
            toast_notifications: false,
            show_mumble_session_summary: true,
            show_audio_voice_panel: true,
            show_vdo_debug_panel: true,
            setup_wizard_completed: true,
        };
        let toml_text = toml::to_string_pretty(&full).expect("toml ser");
        assert_eq!(
            toml::from_str::<UiSettings>(&toml_text).expect("toml de"),
            full
        );

        let json_text = serde_json::to_string(&full).expect("json ser");
        assert_eq!(
            serde_json::from_str::<UiSettings>(&json_text).expect("json de"),
            full
        );

        let partial: UiSettings =
            toml::from_str("theme = \"light\"\nfuture_ui_opt = true\n").expect("partial");
        assert_eq!(partial.theme, UiTheme::Light);
        assert_eq!(partial.color_scheme, None);
        assert_eq!(partial.density, UiDensity::Standard);
        assert!(!partial.minimize_to_tray_on_close);
        assert!(!partial.auto_update);
        assert!(partial.notifications_enabled);
        assert!(partial.toast_notifications);
        assert!(!partial.show_mumble_session_summary);
        assert!(!partial.show_audio_voice_panel);
        assert!(!partial.show_vdo_debug_panel);
        assert!(partial.setup_wizard_completed);

        let fresh: UiSettings =
            toml::from_str("setup_wizard_completed = false\n").expect("explicit wizard state");
        assert!(!fresh.setup_wizard_completed);

        let custom: UiSettings =
            toml::from_str("theme = \"dark\"\ncolor_scheme = \"ocean-2\"\n").expect("scheme");
        assert_eq!(custom.color_scheme.as_deref(), Some("ocean-2"));
        custom.validate().expect("valid scheme id");
        let legacy_scheme: UiSettings =
            toml::from_str("theme = \"dark\"\ncustom_theme = \"ocean-2\"\n").expect("legacy");
        assert_eq!(legacy_scheme.color_scheme.as_deref(), Some("ocean-2"));
        let invalid = UiSettings {
            color_scheme: Some("../escape".to_owned()),
            ..UiSettings::default()
        };
        assert!(invalid.validate().is_err());

        let legacy: UiSettings =
            toml::from_str("minimize_to_tray_on_close = true\n").expect("legacy ui");
        assert!(!legacy.auto_update);
        assert!(legacy.notifications_enabled);
        assert!(legacy.toast_notifications);
        let opt_in: UiSettings = toml::from_str("auto_update = true\n").expect("opt in ui");
        assert!(opt_in.auto_update);
        let muted: UiSettings =
            toml::from_str("notifications_enabled = false\ntoast_notifications = false\n")
                .expect("notification prefs");
        assert!(!muted.notifications_enabled);
        assert!(!muted.toast_notifications);
        let debug: UiSettings = toml::from_str(
            "show_mumble_session_summary = true\nshow_audio_voice_panel = true\nshow_vdo_debug_panel = true\n",
        )
        .expect("debug ui");
        assert!(debug.show_mumble_session_summary);
        assert!(debug.show_audio_voice_panel);
        assert!(debug.show_vdo_debug_panel);

        for bad in ["", "   ", "Ctrl\nM", "Ctrl\0D"] {
            let s1 = UiSettings {
                mute_shortcut: Some(bad.to_owned()),
                ..UiSettings::default()
            };
            assert!(s1.validate().is_err());
            let s2 = UiSettings {
                deafen_shortcut: Some(bad.to_owned()),
                ..UiSettings::default()
            };
            assert!(s2.validate().is_err());
        }
    }
}
