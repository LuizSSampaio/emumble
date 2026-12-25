use serde::{Deserialize, Serialize};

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

/// Persisted interface appearance, shortcut, and tray behavior preferences.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawUiSettings")]
pub struct UiSettings {
    #[serde(default)]
    pub theme: UiTheme,
    #[serde(default)]
    pub density: UiDensity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mute_shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deafen_shortcut: Option<String>,
    #[serde(default)]
    pub minimize_to_tray_on_close: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawUiSettings {
    theme: UiTheme,
    density: UiDensity,
    mute_shortcut: Option<String>,
    deafen_shortcut: Option<String>,
    minimize_to_tray_on_close: bool,
}

impl TryFrom<RawUiSettings> for UiSettings {
    type Error = EmumbleError;

    fn try_from(raw: RawUiSettings) -> Result<Self> {
        let settings = Self {
            theme: raw.theme,
            density: raw.density,
            mute_shortcut: raw.mute_shortcut,
            deafen_shortcut: raw.deafen_shortcut,
            minimize_to_tray_on_close: raw.minimize_to_tray_on_close,
        };
        settings.validate()?;
        Ok(settings)
    }
}

fn validate_optional_shortcut(field: &str, value: Option<&str>) -> Result<()> {
    if let Some(s) = value {
        if s.chars().any(char::is_control) {
            return Err(EmumbleError::validation(format!(
                "{field} cannot contain control characters"
            )));
        }
        if s.trim().is_empty() {
            return Err(EmumbleError::validation(format!(
                "{field} cannot be empty or whitespace-only when set"
            )));
        }
    }
    Ok(())
}

impl UiSettings {
    pub fn validate(&self) -> Result<()> {
        validate_optional_shortcut("mute_shortcut", self.mute_shortcut.as_deref())?;
        validate_optional_shortcut("deafen_shortcut", self.deafen_shortcut.as_deref())?;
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
        def.validate().expect("default ui valid");

        let full = UiSettings {
            theme: UiTheme::System,
            density: UiDensity::Compact,
            mute_shortcut: Some("Ctrl+M".to_owned()),
            deafen_shortcut: Some("Ctrl+D".to_owned()),
            minimize_to_tray_on_close: true,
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
        assert_eq!(partial.density, UiDensity::Standard);
        assert!(!partial.minimize_to_tray_on_close);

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
