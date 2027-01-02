//! Versioned TOML/JSON parsing, migration helpers, and shared store persistence trait.

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;
use std::path::Path;
use std::str::FromStr;

use serde::de::{self, DeserializeOwned, MapAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::config::{CURRENT_SCHEMA_VERSION, ensure_supported_schema_version};
use crate::error::{EmumbleError, Result};
use crate::storage::{self, FileSensitivity};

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

impl<T> LoadedVersioned<T> {
    /// Maps the loaded value while preserving schema version, migration, and existence metadata.
    pub fn try_map<U, E>(
        self,
        map: impl FnOnce(T) -> std::result::Result<U, E>,
    ) -> std::result::Result<LoadedVersioned<U>, E> {
        Ok(LoadedVersioned {
            value: map(self.value)?,
            source_version: self.source_version,
            migrated: self.migrated,
            existed: self.existed,
        })
    }
}

/// Shared persistence operations for versioned TOML configuration stores.
pub(crate) trait VersionedTomlStore: Sized + Default + Serialize + DeserializeOwned {
    const SENSITIVITY: FileSensitivity;

    fn validate_store(&self) -> Result<()>;

    fn from_toml_str(raw: &str, path: &Path) -> Result<LoadedVersioned<Self>> {
        parse_toml_versioned(raw, path, noop_toml_migration)
    }

    fn load_from_path(path: &Path) -> Result<LoadedVersioned<Self>> {
        load_toml_versioned(path, noop_toml_migration)
    }

    fn to_toml_string(&self, path: &Path) -> Result<String> {
        self.validate_store()?;
        serialize_toml_pretty(self, path)
    }

    fn save_to_path(&self, path: &Path) -> Result<()> {
        let content = self.to_toml_string(path)?;
        storage::write_atomic(path, content.as_bytes(), Self::SENSITIVITY)
    }
}

/// Serializes a versioned map with stringified keys, emitting `schema_version` before `entries`.
pub(crate) fn serialize_versioned_map<S, K, V>(
    serializer: S,
    struct_name: &'static str,
    schema_version: u32,
    entries: &BTreeMap<K, V>,
) -> std::result::Result<S::Ok, S::Error>
where
    S: Serializer,
    K: fmt::Display,
    V: Serialize,
{
    let wire_entries: BTreeMap<String, &V> = entries
        .iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect();
    let mut state = serializer.serialize_struct(struct_name, 2)?;
    state.serialize_field(SCHEMA_VERSION_KEY, &schema_version)?;
    state.serialize_field("entries", &wire_entries)?;
    state.end()
}

/// Deserializes a map keyed by stringified `K`, rejecting duplicate canonical keys.
pub(crate) fn deserialize_unique_keyed_map<'de, D, K, V>(
    deserializer: D,
    key_kind: &'static str,
    expecting: &'static str,
) -> std::result::Result<BTreeMap<K, V>, D::Error>
where
    D: Deserializer<'de>,
    K: FromStr + Ord + fmt::Display,
    K::Err: fmt::Display,
    V: Deserialize<'de>,
{
    struct UniqueKeyedMapVisitor<K, V> {
        key_kind: &'static str,
        expecting: &'static str,
        marker: PhantomData<fn() -> (K, V)>,
    }

    impl<'de, K, V> Visitor<'de> for UniqueKeyedMapVisitor<K, V>
    where
        K: FromStr + Ord + fmt::Display,
        K::Err: fmt::Display,
        V: Deserialize<'de>,
    {
        type Value = BTreeMap<K, V>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.expecting)
        }

        fn visit_map<A>(self, mut access: A) -> std::result::Result<Self::Value, A::Error>
        where
            A: MapAccess<'de>,
        {
            let mut map = BTreeMap::new();
            while let Some((raw_key, value)) = access.next_entry::<String, V>()? {
                let key = raw_key.parse::<K>().map_err(de::Error::custom)?;
                if map.contains_key(&key) {
                    return Err(de::Error::custom(format!(
                        "duplicate normalized {} key '{key}' (from {raw_key:?})",
                        self.key_kind
                    )));
                }
                map.insert(key, value);
            }
            Ok(map)
        }
    }

    deserializer.deserialize_map(UniqueKeyedMapVisitor::<K, V> {
        key_kind,
        expecting,
        marker: PhantomData,
    })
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

    ensure_supported_schema_version(source_version)?;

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

/// Default no-op migration hook for JSON documents.
pub fn noop_json_migration(_obj: &mut serde_json::Map<String, serde_json::Value>) -> Result<()> {
    Ok(())
}

/// Parses a versioned JSON document up to `max_version` without touching the filesystem.
///
/// Missing or older `schema_version` runs `migrate(source_version, &mut obj)` and then
/// stamps `schema_version = max_version`. Future versions return
/// [`EmumbleError::UnsupportedSchemaVersion`].
pub fn parse_json_versioned_with_max<T, F>(
    raw: &str,
    path: &Path,
    max_version: u32,
    migrate: F,
) -> Result<LoadedVersioned<T>>
where
    T: DeserializeOwned,
    F: FnOnce(u32, &mut serde_json::Map<String, serde_json::Value>) -> Result<()>,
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

    if source_version > max_version {
        return Err(EmumbleError::UnsupportedSchemaVersion {
            found: source_version,
            max_supported: max_version,
        });
    }

    let migrated = source_version < max_version;
    if migrated {
        migrate(source_version, &mut obj)?;
        obj.insert(
            SCHEMA_VERSION_KEY.to_owned(),
            serde_json::json!(max_version),
        );
        tracing::info!(
            path = %path.display(),
            from = source_version,
            to = max_version,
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

/// Parses a versioned JSON configuration string using [`CURRENT_SCHEMA_VERSION`].
pub fn parse_json_versioned<T, F>(
    raw: &str,
    path: &Path,
    migrate_v0_to_v1: F,
) -> Result<LoadedVersioned<T>>
where
    T: DeserializeOwned,
    F: FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> Result<()>,
{
    parse_json_versioned_with_max(raw, path, CURRENT_SCHEMA_VERSION, |_, obj| {
        migrate_v0_to_v1(obj)
    })
}

/// Loads and migrates a versioned JSON configuration file read-only.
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
