//! JSON custom theme schema, validation, and serialization.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::super::ui::UiTheme;
use crate::config::migration::{noop_json_migration, parse_json_versioned};
use crate::error::{EmumbleError, Result};
use crate::storage::{self, FileSensitivity};

/// Current schema version for custom theme JSON documents.
pub const CURRENT_THEME_SCHEMA_VERSION: u32 = 1;

/// Number of accent color slots every custom theme must define.
pub const ACCENT_COUNT: usize = 6;

/// Base appearance used for scrims, native window chrome, and fallbacks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeAppearance {
    #[default]
    Dark,
    Light,
}

impl ThemeAppearance {
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

/// A selected built-in or custom theme.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ThemeChoice {
    Builtin(UiTheme),
    Custom(String),
}

macro_rules! theme_color_fields {
    ($( $field:ident => $label:literal ),+ $(,)?) => {
        /// All semantic color tokens used by the Rune shell.
        #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct ThemeColors {
            $( pub $field: String, )+
        }

        impl ThemeColors {
            /// Ordered `(json_key, human_label)` pairs for editors and validation.
            pub const FIELDS: &'static [(&'static str, &'static str)] =
                &[ $( (stringify!($field), $label), )+ ];

            pub fn get(&self, key: &str) -> Option<&str> {
                match key {
                    $( stringify!($field) => Some(&self.$field), )+
                    _ => None,
                }
            }

            pub fn get_mut(&mut self, key: &str) -> Option<&mut String> {
                match key {
                    $( stringify!($field) => Some(&mut self.$field), )+
                    _ => None,
                }
            }
        }
    };
}

theme_color_fields! {
    bg => "Background",
    card => "Card",
    card_border => "Card border",
    text => "Text",
    text_secondary => "Secondary text",
    separator => "Separator",
    control_track => "Control track",
    control_off => "Control off",
    indicator => "Indicator",
    knob => "Knob",
    hover => "Hover overlay",
    press => "Press overlay",
    shadow => "Shadow",
    shadow_soft => "Soft shadow",
    edge => "Edge shadow",
    knob_shadow => "Knob shadow",
}

/// A user-authored JSON theme document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomTheme {
    #[serde(default)]
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub appearance: ThemeAppearance,
    #[serde(default)]
    pub colors: ThemeColors,
    #[serde(default)]
    pub accents: Vec<String>,
}

impl CustomTheme {
    /// Parses and validates a versioned JSON theme document without touching disk.
    pub fn from_json_str(raw: &str, path: &Path) -> Result<Self> {
        let loaded = parse_json_versioned::<Self, _>(raw, path, noop_json_migration)?;
        let mut theme = loaded.value;
        theme.schema_version = CURRENT_THEME_SCHEMA_VERSION;
        theme.validate()?;
        Ok(theme)
    }

    /// Serializes this theme as pretty-printed JSON after validating it.
    pub fn to_json_string(&self) -> Result<String> {
        self.validate()?;
        let mut text = serde_json::to_string_pretty(self)
            .map_err(|err| EmumbleError::validation(format!("failed to serialize theme: {err}")))?;
        text.push('\n');
        Ok(text)
    }

    /// Atomically writes `<dir>/<id>.json` and returns the written path.
    pub fn save_to_dir(&self, dir: &Path) -> Result<std::path::PathBuf> {
        let content = self.to_json_string()?;
        let path = dir.join(format!("{}.json", self.id));
        storage::write_atomic(&path, content.as_bytes(), FileSensitivity::Standard)?;
        Ok(path)
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema_version > CURRENT_THEME_SCHEMA_VERSION {
            return Err(EmumbleError::UnsupportedSchemaVersion {
                found: self.schema_version,
                max_supported: CURRENT_THEME_SCHEMA_VERSION,
            });
        }
        validate_theme_id(&self.id)?;
        validate_name(&self.name)?;
        for &(key, label) in ThemeColors::FIELDS {
            let value = self.colors.get(key).unwrap_or_default();
            validate_hex_color(key, value).map_err(|err| {
                EmumbleError::validation(format!("colors.{key} ({label}): {err}"))
            })?;
        }
        if self.accents.len() != ACCENT_COUNT {
            return Err(EmumbleError::validation(format!(
                "accents must contain exactly {ACCENT_COUNT} colors (found {})",
                self.accents.len()
            )));
        }
        for (idx, color) in self.accents.iter().enumerate() {
            validate_hex_color("accents", color)
                .map_err(|err| EmumbleError::validation(format!("accents[{idx}]: {err}")))?;
        }
        Ok(())
    }
}

/// Validates a custom theme id safe for use as a JSON file stem.
pub fn validate_theme_id(id: &str) -> Result<()> {
    let valid = !id.is_empty()
        && id.len() <= 48
        && id.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if valid {
        Ok(())
    } else {
        Err(EmumbleError::validation(
            "theme id must be 1..=48 lowercase ASCII letters, digits, '-' or '_'",
        ))
    }
}

fn validate_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.trim() != name {
        return Err(EmumbleError::validation(
            "theme name cannot be empty or have leading/trailing whitespace",
        ));
    }
    if name.len() > 64 {
        return Err(EmumbleError::validation(
            "theme name cannot exceed 64 characters",
        ));
    }
    if name.chars().any(char::is_control) {
        return Err(EmumbleError::validation(
            "theme name cannot contain control characters",
        ));
    }
    Ok(())
}

/// Validates a CSS-style hex color accepted by Rune (`#rgb`, `#rrggbb`, `#rrggbbaa`).
pub fn validate_hex_color(field: &str, raw: &str) -> Result<()> {
    let Some(hex) = raw.strip_prefix('#') else {
        return Err(EmumbleError::validation(format!(
            "{field} must start with '#'"
        )));
    };
    if !matches!(hex.len(), 3 | 6 | 8) {
        return Err(EmumbleError::validation(format!(
            "{field} must have 3, 6, or 8 hex digits"
        )));
    }
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(EmumbleError::validation(format!(
            "{field} contains non-hex digits"
        )));
    }
    Ok(())
}
