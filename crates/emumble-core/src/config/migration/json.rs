use std::path::Path;

use serde::de::DeserializeOwned;

use super::{LoadedVersioned, SCHEMA_VERSION_KEY};
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::error::{EmumbleError, Result};
use crate::storage;

/// Default no-op `v0 -> v1` migration hook for JSON documents.
pub fn noop_json_migration(_obj: &mut serde_json::Map<String, serde_json::Value>) -> Result<()> {
    Ok(())
}

/// Parses a versioned JSON configuration string without touching the filesystem.
///
/// Missing or explicit `0` `schema_version` runs `migrate_v0_to_v1` first and then
/// stamps `schema_version = CURRENT_SCHEMA_VERSION`. Explicit `null`, negative
/// numbers, floats, strings, booleans, arrays, or objects return
/// [`EmumbleError::ConfigParse`].
pub fn parse_json_versioned<T, F>(
    raw: &str,
    path: &Path,
    migrate_v0_to_v1: F,
) -> Result<LoadedVersioned<T>>
where
    T: DeserializeOwned,
    F: FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> Result<()>,
{
    let parsed: serde_json::Value = serde_json::from_str(raw)
        .map_err(|err| EmumbleError::config_parse(path, err.to_string()))?;

    let serde_json::Value::Object(mut obj) = parsed else {
        return Err(EmumbleError::config_parse(
            path,
            format!(
                "expected JSON root object, found {}",
                json_type_name(&parsed)
            ),
        ));
    };

    let source_version = match obj.get(SCHEMA_VERSION_KEY) {
        None => 0,
        Some(serde_json::Value::Number(n)) => {
            let v_u64 = n.as_u64().ok_or_else(|| {
                EmumbleError::config_parse(
                    path,
                    format!("'{SCHEMA_VERSION_KEY}' must be a non-negative integer, found number"),
                )
            })?;
            u32::try_from(v_u64).map_err(|_| {
                EmumbleError::config_parse(
                    path,
                    format!("invalid '{SCHEMA_VERSION_KEY}' integer out of u32 range"),
                )
            })?
        }
        Some(other) => {
            return Err(EmumbleError::config_parse(
                path,
                format!(
                    "'{SCHEMA_VERSION_KEY}' must be a non-negative integer, found {}",
                    json_type_name(other)
                ),
            ));
        }
    };

    if source_version > CURRENT_SCHEMA_VERSION {
        return Err(EmumbleError::UnsupportedSchemaVersion {
            found: source_version,
            max_supported: CURRENT_SCHEMA_VERSION,
        });
    }

    let migrated = source_version < CURRENT_SCHEMA_VERSION;
    if migrated {
        migrate_v0_to_v1(&mut obj)?;
        obj.insert(
            SCHEMA_VERSION_KEY.to_owned(),
            serde_json::json!(CURRENT_SCHEMA_VERSION),
        );
        tracing::info!(
            path = %path.display(),
            from = source_version,
            to = CURRENT_SCHEMA_VERSION,
            "migrating configuration schema"
        );
    }

    let value: T = serde_json::from_value(serde_json::Value::Object(obj))
        .map_err(|err| EmumbleError::config_parse(path, err.to_string()))?;

    Ok(LoadedVersioned {
        value,
        source_version,
        migrated,
        existed: true,
    })
}

/// Loads and migrates a versioned JSON configuration file read-only.
///
/// Missing files return `T::default()` with `existed = false`. Corrupt or
/// unsupported files are never overwritten or modified.
pub fn load_json_versioned<T, F>(path: &Path, migrate_v0_to_v1: F) -> Result<LoadedVersioned<T>>
where
    T: Default + DeserializeOwned,
    F: FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> Result<()>,
{
    match storage::read_optional_string(path)? {
        None => Ok(LoadedVersioned {
            value: T::default(),
            source_version: CURRENT_SCHEMA_VERSION,
            migrated: false,
            existed: false,
        }),
        Some(raw) => parse_json_versioned(&raw, path, migrate_v0_to_v1),
    }
}

fn json_type_name(val: &serde_json::Value) -> &'static str {
    match val {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}
