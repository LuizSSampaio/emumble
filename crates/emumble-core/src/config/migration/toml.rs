use std::path::Path;

use serde::de::DeserializeOwned;

use super::{LoadedVersioned, SCHEMA_VERSION_KEY};
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::error::{EmumbleError, Result};
use crate::storage;

/// Default no-op `v0 -> v1` migration hook for TOML documents.
pub fn noop_toml_migration(_table: &mut toml::Table) -> Result<()> {
    Ok(())
}

/// Parses a versioned TOML configuration string without touching the filesystem.
///
/// Missing or explicit `0` `schema_version` runs `migrate_v0_to_v1` first and then
/// stamps `schema_version = CURRENT_SCHEMA_VERSION`. Future versions return
/// [`EmumbleError::UnsupportedSchemaVersion`].
pub fn parse_toml_versioned<T, F>(
    raw: &str,
    path: &Path,
    migrate_v0_to_v1: F,
) -> Result<LoadedVersioned<T>>
where
    T: DeserializeOwned,
    F: FnOnce(&mut toml::Table) -> Result<()>,
{
    let parsed: toml::Value = toml::from_str(raw)
        .map_err(|err| EmumbleError::config_parse(path, format_toml_error(&err)))?;

    let toml::Value::Table(mut table) = parsed else {
        return Err(EmumbleError::config_parse(
            path,
            format!("expected TOML root table, found {}", parsed.type_str()),
        ));
    };

    let source_version = match table.get(SCHEMA_VERSION_KEY) {
        None => 0,
        Some(toml::Value::Integer(n)) => u32::try_from(*n).map_err(|_| {
            EmumbleError::config_parse(
                path,
                format!("invalid '{SCHEMA_VERSION_KEY}' integer out of u32 range"),
            )
        })?,
        Some(other) => {
            return Err(EmumbleError::config_parse(
                path,
                format!(
                    "'{SCHEMA_VERSION_KEY}' must be a non-negative integer, found {}",
                    other.type_str()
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
        migrate_v0_to_v1(&mut table)?;
        table.insert(
            SCHEMA_VERSION_KEY.to_owned(),
            toml::Value::Integer(i64::from(CURRENT_SCHEMA_VERSION)),
        );
        tracing::info!(
            path = %path.display(),
            from = source_version,
            to = CURRENT_SCHEMA_VERSION,
            "migrating configuration schema"
        );
    }

    let value: T = toml::Value::Table(table)
        .try_into()
        .map_err(|err: toml::de::Error| {
            EmumbleError::config_parse(path, format_toml_error(&err))
        })?;

    Ok(LoadedVersioned {
        value,
        source_version,
        migrated,
        existed: true,
    })
}

/// Loads and migrates a versioned TOML configuration file read-only.
///
/// Missing files return `T::default()` with `existed = false`. Corrupt or
/// unsupported files are never overwritten or modified.
pub fn load_toml_versioned<T, F>(path: &Path, migrate_v0_to_v1: F) -> Result<LoadedVersioned<T>>
where
    T: Default + DeserializeOwned,
    F: FnOnce(&mut toml::Table) -> Result<()>,
{
    match storage::read_optional_string(path)? {
        None => Ok(LoadedVersioned {
            value: T::default(),
            source_version: CURRENT_SCHEMA_VERSION,
            migrated: false,
            existed: false,
        }),
        Some(raw) => parse_toml_versioned(&raw, path, migrate_v0_to_v1),
    }
}

fn format_toml_error(err: &toml::de::Error) -> String {
    // Use `err.message()` rather than `err.to_string()` so secret TOML source lines
    // (such as passwords or access tokens) are never echoed into errors or logs.
    match err.span() {
        Some(span) => format!("{} (at byte {}..{})", err.message(), span.start, span.end),
        None => err.message().to_owned(),
    }
}
