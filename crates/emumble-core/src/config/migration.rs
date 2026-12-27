mod json;
mod toml;

#[cfg(test)]
mod tests;

pub use json::{load_json_versioned, noop_json_migration, parse_json_versioned};
pub use toml::{load_toml_versioned, noop_toml_migration, parse_toml_versioned};

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;
use std::path::Path;
use std::str::FromStr;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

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
