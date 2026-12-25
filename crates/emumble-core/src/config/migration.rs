mod json;
mod toml;

#[cfg(test)]
mod tests;

pub use json::{load_json_versioned, noop_json_migration, parse_json_versioned};
pub use toml::{load_toml_versioned, noop_toml_migration, parse_toml_versioned};

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{EmumbleError, Result};

/// Key storing the schema version integer in persisted configuration files.
pub const SCHEMA_VERSION_KEY: &str = "schema_version";

/// Deserializes an optional `schema_version` field while rejecting explicit `null`.
///
/// Pair with `#[serde(default)]` so absent keys decode as `None` (v0) while
/// present non-`u32` values (including `null`) fail deserialization.
pub(crate) fn deserialize_non_null_schema_version<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    u32::deserialize(deserializer).map(Some)
}

/// Result of parsing or loading a versioned configuration document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedVersioned<T> {
    pub value: T,
    pub source_version: u32,
    pub migrated: bool,
    pub existed: bool,
}

/// Serializes a typed configuration struct as pretty-printed TOML.
///
/// Callers must declare `schema_version` and other scalar fields before tables
/// and struct arrays to satisfy TOML serialization ordering rules.
pub fn serialize_toml_pretty<T: Serialize>(value: &T, path: &Path) -> Result<String> {
    ::toml::to_string_pretty(value).map_err(|err| {
        EmumbleError::validation(format!(
            "failed to serialize configuration for {}: {err}",
            path.display()
        ))
    })
}
