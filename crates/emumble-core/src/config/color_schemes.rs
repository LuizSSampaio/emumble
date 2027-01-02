//! Color scheme data model, bundled palettes, versioned JSON parsing, and directory library.

#[cfg(test)]
mod tests;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::migration::parse_json_versioned_with_max;
use crate::config::validation::reject_control_chars;
use crate::error::{EmumbleError, Result};
use crate::storage::{self, FileSensitivity};

/// Current schema version for color scheme JSON documents.
pub const CURRENT_COLOR_SCHEME_SCHEMA_VERSION: u32 = 2;

/// Number of accent color slots every color scheme variant must define.
pub const ACCENT_COUNT: usize = 6;

const BUNDLED: &[(&str, &str)] = &[
    (
        "catppuccin",
        include_str!("color_schemes/builtin/catppuccin.json"),
    ),
    (
        "gruvbox",
        include_str!("color_schemes/builtin/gruvbox.json"),
    ),
    ("nord", include_str!("color_schemes/builtin/nord.json")),
    (
        "rose-pine",
        include_str!("color_schemes/builtin/rose-pine.json"),
    ),
    (
        "solarized",
        include_str!("color_schemes/builtin/solarized.json"),
    ),
];

/// Selects the dark or light variant of a color scheme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeVariantKind {
    #[default]
    Dark,
    Light,
}

impl ThemeVariantKind {
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }

    pub const fn for_dark(dark: bool) -> Self {
        if dark { Self::Dark } else { Self::Light }
    }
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

/// One dark or light palette inside a color scheme.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeVariant {
    pub colors: ThemeColors,
    pub accents: Vec<String>,
}

/// A user-authored color scheme with dark and light variants.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorScheme {
    #[serde(default)]
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub dark: ThemeVariant,
    #[serde(default)]
    pub light: ThemeVariant,
}

impl ColorScheme {
    /// Parses and validates a versioned JSON color scheme without touching disk.
    pub fn from_json_str(raw: &str, path: &Path) -> Result<Self> {
        let loaded = parse_json_versioned_with_max::<Self, _>(
            raw,
            path,
            CURRENT_COLOR_SCHEME_SCHEMA_VERSION,
            |_, obj| migrate_legacy(obj, path),
        )?;
        let mut scheme = loaded.value;
        scheme.schema_version = CURRENT_COLOR_SCHEME_SCHEMA_VERSION;
        scheme.validate()?;
        Ok(scheme)
    }

    /// Serializes this color scheme as pretty-printed JSON after validating it.
    pub fn to_json_string(&self) -> Result<String> {
        self.validate()?;
        let mut text = serde_json::to_string_pretty(self).map_err(|err| {
            EmumbleError::validation(format!("failed to serialize color scheme: {err}"))
        })?;
        text.push('\n');
        Ok(text)
    }

    /// Atomically writes `<dir>/<id>.json` and returns the written path.
    pub fn save_to_dir(&self, dir: &Path) -> Result<PathBuf> {
        let content = self.to_json_string()?;
        let path = dir.join(format!("{}.json", self.id));
        storage::write_atomic(&path, content.as_bytes(), FileSensitivity::Standard)?;
        Ok(path)
    }

    pub fn variant(&self, kind: ThemeVariantKind) -> &ThemeVariant {
        match kind {
            ThemeVariantKind::Dark => &self.dark,
            ThemeVariantKind::Light => &self.light,
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema_version > CURRENT_COLOR_SCHEME_SCHEMA_VERSION {
            return Err(EmumbleError::UnsupportedSchemaVersion {
                found: self.schema_version,
                max_supported: CURRENT_COLOR_SCHEME_SCHEMA_VERSION,
            });
        }
        validate_theme_id(&self.id)?;
        validate_name(&self.name)?;
        validate_variant("dark", &self.dark)?;
        validate_variant("light", &self.light)?;
        Ok(())
    }
}

fn migrate_legacy(obj: &mut serde_json::Map<String, Value>, path: &Path) -> Result<()> {
    if obj.contains_key("dark") && obj.contains_key("light") {
        return Ok(());
    }
    match obj.remove("appearance") {
        None => {}
        Some(Value::String(value)) if value == "dark" || value == "light" => {}
        Some(other) => {
            return Err(EmumbleError::config_parse(
                path,
                format!("invalid legacy appearance value: {other}"),
            ));
        }
    }
    let colors = obj
        .remove("colors")
        .unwrap_or_else(|| serde_json::json!({}));
    let accents = obj
        .remove("accents")
        .unwrap_or_else(|| serde_json::json!([]));
    let variant = serde_json::json!({ "colors": colors, "accents": accents });
    obj.insert("dark".to_owned(), variant.clone());
    obj.insert("light".to_owned(), variant);
    Ok(())
}

fn hex_color_error(field: &str, raw: &str) -> Option<String> {
    let Some(hex) = raw.strip_prefix('#') else {
        return Some(format!("{field} must start with '#'"));
    };
    if !matches!(hex.len(), 3 | 6 | 8) {
        return Some(format!("{field} must have 3, 6, or 8 hex digits"));
    }
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(format!("{field} contains non-hex digits"));
    }
    None
}

fn validate_variant(prefix: &str, variant: &ThemeVariant) -> Result<()> {
    for &(key, label) in ThemeColors::FIELDS {
        let value = variant.colors.get(key).unwrap_or_default();
        if let Some(reason) = hex_color_error(key, value) {
            return Err(EmumbleError::validation(format!(
                "{prefix}.colors.{key} ({label}): {reason}"
            )));
        }
    }
    if variant.accents.len() != ACCENT_COUNT {
        return Err(EmumbleError::validation(format!(
            "{prefix}.accents must contain exactly {ACCENT_COUNT} colors (found {})",
            variant.accents.len()
        )));
    }
    for (idx, color) in variant.accents.iter().enumerate() {
        if let Some(reason) = hex_color_error("accents", color) {
            return Err(EmumbleError::validation(format!(
                "{prefix}.accents[{idx}]: {reason}"
            )));
        }
    }
    Ok(())
}

/// Validates a color scheme id safe for use as a JSON file stem.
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
            "color scheme id must be 1..=48 lowercase ASCII letters, digits, '-' or '_'",
        ))
    }
}

fn validate_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.trim() != name {
        return Err(EmumbleError::validation(
            "color scheme name cannot be empty or have leading/trailing whitespace",
        ));
    }
    if name.chars().count() > 64 {
        return Err(EmumbleError::validation(
            "color scheme name cannot exceed 64 characters",
        ));
    }
    reject_control_chars("color scheme name", name)
}

/// Validates a CSS-style hex color accepted by Rune (`#rgb`, `#rrggbb`, `#rrggbbaa`).
pub fn validate_hex_color(field: &str, raw: &str) -> Result<()> {
    match hex_color_error(field, raw) {
        None => Ok(()),
        Some(reason) => Err(EmumbleError::validation(reason)),
    }
}

/// Returns all built-in color schemes in display order.
pub fn builtin_color_schemes() -> &'static [ColorScheme] {
    static SCHEMES: OnceLock<Vec<ColorScheme>> = OnceLock::new();
    SCHEMES.get_or_init(|| {
        BUNDLED
            .iter()
            .map(|(id, raw)| {
                let path = Path::new("builtin").join(format!("{id}.json"));
                ColorScheme::from_json_str(raw, &path)
                    .unwrap_or_else(|err| panic!("invalid bundled color scheme '{id}': {err}"))
            })
            .collect()
    })
}

/// Returns one built-in color scheme by id.
pub fn builtin_color_scheme(id: &str) -> Option<&'static ColorScheme> {
    builtin_color_schemes()
        .iter()
        .find(|scheme| scheme.id == id)
}

/// Returns whether `id` names a bundled color scheme.
pub fn is_builtin_color_scheme(id: &str) -> bool {
    builtin_color_scheme(id).is_some()
}

/// Sorted collection of validated color schemes keyed by their unique `id`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColorSchemeLibrary {
    schemes: Vec<ColorScheme>,
}

impl ColorSchemeLibrary {
    /// Loads every `*.json` scheme file in `dir`. A missing directory yields an empty library.
    pub fn load_from_dir(dir: &Path) -> Result<Self> {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(EmumbleError::storage_io(dir, err)),
        };
        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|err| EmumbleError::storage_io(dir, err))?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("json") && path.is_file() {
                paths.push(path);
            }
        }
        paths.sort();

        let mut library = Self::default();
        for path in paths {
            let raw = std::fs::read_to_string(&path)
                .map_err(|err| EmumbleError::storage_io(&path, err))?;
            let scheme = ColorScheme::from_json_str(&raw, &path)?;
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or_else(|| {
                    EmumbleError::config_parse(&path, "scheme file name is not valid UTF-8")
                })?;
            if stem != scheme.id {
                return Err(EmumbleError::config_parse(
                    &path,
                    format!(
                        "color scheme id {:?} does not match file name {:?}",
                        scheme.id, stem
                    ),
                ));
            }
            if library.get(&scheme.id).is_some() {
                return Err(EmumbleError::validation(format!(
                    "duplicate color scheme id '{}'",
                    scheme.id
                )));
            }
            library.schemes.push(scheme);
        }
        library.sort();
        Ok(library)
    }

    pub fn schemes(&self) -> &[ColorScheme] {
        &self.schemes
    }

    pub fn get(&self, id: &str) -> Option<&ColorScheme> {
        self.schemes.iter().find(|scheme| scheme.id == id)
    }

    /// Validates and inserts (or replaces) `scheme`, keeping schemes sorted by display name.
    pub fn upsert(&mut self, scheme: ColorScheme) -> Result<()> {
        scheme.validate()?;
        if let Some(existing) = self.schemes.iter_mut().find(|item| item.id == scheme.id) {
            *existing = scheme;
        } else {
            self.schemes.push(scheme);
        }
        self.sort();
        Ok(())
    }

    /// Removes a scheme by id, returning it when present.
    pub fn remove(&mut self, id: &str) -> Option<ColorScheme> {
        let pos = self.schemes.iter().position(|scheme| scheme.id == id)?;
        Some(self.schemes.remove(pos))
    }

    fn sort(&mut self) {
        self.schemes.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
    }
}

/// Returns the canonical JSON path for a validated color scheme id inside `dir`.
pub fn color_scheme_file_path(dir: &Path, id: &str) -> Result<PathBuf> {
    validate_theme_id(id)?;
    Ok(dir.join(format!("{id}.json")))
}
