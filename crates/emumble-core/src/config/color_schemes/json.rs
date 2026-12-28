//! Versioned JSON parsing and legacy theme migration for color schemes.

use std::path::Path;

use serde_json::Value;

use crate::config::migration::SCHEMA_VERSION_KEY;
use crate::error::{EmumbleError, Result};

use super::model::{CURRENT_COLOR_SCHEME_SCHEMA_VERSION, ColorScheme, ThemeVariantKind};

pub(super) fn parse_scheme(raw: &str, path: &Path) -> Result<ColorScheme> {
    let parsed: Value = serde_json::from_str(raw)
        .map_err(|err| EmumbleError::config_parse(path, err.to_string()))?;
    let Value::Object(mut obj) = parsed else {
        return Err(EmumbleError::config_parse(
            path,
            "expected JSON root object for color scheme",
        ));
    };
    let source_version = read_version(&obj, path)?;
    if source_version > CURRENT_COLOR_SCHEME_SCHEMA_VERSION {
        return Err(EmumbleError::UnsupportedSchemaVersion {
            found: source_version,
            max_supported: CURRENT_COLOR_SCHEME_SCHEMA_VERSION,
        });
    }
    if source_version < CURRENT_COLOR_SCHEME_SCHEMA_VERSION {
        migrate_legacy(&mut obj, path)?;
        obj.insert(
            SCHEMA_VERSION_KEY.to_owned(),
            serde_json::json!(CURRENT_COLOR_SCHEME_SCHEMA_VERSION),
        );
    }
    let mut scheme: ColorScheme = serde_json::from_value(Value::Object(obj))
        .map_err(|err| EmumbleError::config_parse(path, err.to_string()))?;
    scheme.schema_version = CURRENT_COLOR_SCHEME_SCHEMA_VERSION;
    scheme.validate()?;
    Ok(scheme)
}

fn read_version(obj: &serde_json::Map<String, Value>, path: &Path) -> Result<u32> {
    match obj.get(SCHEMA_VERSION_KEY) {
        None => Ok(0),
        Some(Value::Number(number)) => {
            let value = number.as_u64().ok_or_else(|| {
                EmumbleError::config_parse(
                    path,
                    format!("'{SCHEMA_VERSION_KEY}' must be a non-negative integer"),
                )
            })?;
            u32::try_from(value).map_err(|_| {
                EmumbleError::config_parse(
                    path,
                    format!("'{SCHEMA_VERSION_KEY}' integer out of u32 range"),
                )
            })
        }
        Some(_) => Err(EmumbleError::config_parse(
            path,
            format!("'{SCHEMA_VERSION_KEY}' must be a non-negative integer"),
        )),
    }
}

fn migrate_legacy(obj: &mut serde_json::Map<String, Value>, path: &Path) -> Result<()> {
    if obj.contains_key("dark") && obj.contains_key("light") {
        return Ok(());
    }
    let appearance = match obj.remove("appearance") {
        None => ThemeVariantKind::Dark,
        Some(Value::String(value)) if value == "dark" => ThemeVariantKind::Dark,
        Some(Value::String(value)) if value == "light" => ThemeVariantKind::Light,
        Some(other) => {
            return Err(EmumbleError::config_parse(
                path,
                format!("invalid legacy appearance value: {other}"),
            ));
        }
    };
    let colors = obj
        .remove("colors")
        .unwrap_or_else(|| serde_json::json!({}));
    let accents = obj
        .remove("accents")
        .unwrap_or_else(|| serde_json::json!([]));
    let variant = serde_json::json!({ "colors": colors, "accents": accents });
    match appearance {
        ThemeVariantKind::Dark => {
            obj.insert("dark".to_owned(), variant.clone());
            obj.insert("light".to_owned(), variant);
        }
        ThemeVariantKind::Light => {
            obj.insert("light".to_owned(), variant.clone());
            obj.insert("dark".to_owned(), variant);
        }
    }
    Ok(())
}
