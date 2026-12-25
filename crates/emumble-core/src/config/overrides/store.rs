use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::model::{DEFAULT_USER_VOLUME, UserLocalOverride, canonical_override_key};
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::config::migration::{
    LoadedVersioned, deserialize_non_null_schema_version, load_toml_versioned, noop_toml_migration,
    parse_toml_versioned, serialize_toml_pretty,
};
use crate::error::{EmumbleError, Result};
use crate::ids::UserOverrideKey;
use crate::storage::{self, FileSensitivity};

/// Versioned store of per-user local volume and mute overrides keyed by [`UserOverrideKey`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "RawUserOverridesStore")]
pub struct UserOverridesStore {
    schema_version: u32,
    entries: BTreeMap<UserOverrideKey, UserLocalOverride>,
}

impl Default for UserOverridesStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

impl Serialize for UserOverridesStore {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        // Emit scalar `schema_version` before `entries` and use TOML-safe string keys.
        let wire_entries: BTreeMap<String, &UserLocalOverride> = self
            .entries
            .iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        let mut state = serializer.serialize_struct("UserOverridesStore", 2)?;
        state.serialize_field("schema_version", &self.schema_version)?;
        state.serialize_field("entries", &wire_entries)?;
        state.end()
    }
}

#[derive(Deserialize)]
struct RawUserOverridesStore {
    #[serde(default, deserialize_with = "deserialize_non_null_schema_version")]
    schema_version: Option<u32>,
    #[serde(default, deserialize_with = "deserialize_unique_override_keys")]
    entries: BTreeMap<UserOverrideKey, UserLocalOverride>,
}

impl TryFrom<RawUserOverridesStore> for UserOverridesStore {
    type Error = EmumbleError;

    fn try_from(raw: RawUserOverridesStore) -> Result<Self> {
        let version = raw.schema_version.unwrap_or(0);
        if version > CURRENT_SCHEMA_VERSION {
            return Err(EmumbleError::UnsupportedSchemaVersion {
                found: version,
                max_supported: CURRENT_SCHEMA_VERSION,
            });
        }
        let store = Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            entries: raw.entries,
        };
        store.validate()?;
        Ok(store)
    }
}

fn deserialize_unique_override_keys<'de, D>(
    deserializer: D,
) -> std::result::Result<BTreeMap<UserOverrideKey, UserLocalOverride>, D::Error>
where
    D: Deserializer<'de>,
{
    struct UniqueOverrideKeysVisitor;

    impl<'de> Visitor<'de> for UniqueOverrideKeysVisitor {
        type Value = BTreeMap<UserOverrideKey, UserLocalOverride>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a map of user override keys to local override entries")
        }

        fn visit_map<A>(self, mut access: A) -> std::result::Result<Self::Value, A::Error>
        where
            A: MapAccess<'de>,
        {
            let mut map = BTreeMap::new();
            while let Some((raw_key, entry)) = access.next_entry::<String, UserLocalOverride>()? {
                let key = raw_key
                    .parse::<UserOverrideKey>()
                    .map_err(de::Error::custom)?;
                if map.contains_key(&key) {
                    return Err(de::Error::custom(format!(
                        "duplicate normalized user override key '{key}' (from {raw_key:?})"
                    )));
                }
                map.insert(key, entry);
            }
            Ok(map)
        }
    }

    deserializer.deserialize_map(UniqueOverrideKeysVisitor)
}

impl UserOverridesStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema_version > CURRENT_SCHEMA_VERSION {
            return Err(EmumbleError::UnsupportedSchemaVersion {
                found: self.schema_version,
                max_supported: CURRENT_SCHEMA_VERSION,
            });
        }
        for (key, entry) in &self.entries {
            let _ = canonical_override_key(key)?;
            entry.validate()?;
        }
        Ok(())
    }

    pub fn get(&self, key: &UserOverrideKey) -> Option<&UserLocalOverride> {
        let canonical = canonical_override_key(key).ok()?;
        self.entries.get(&canonical)
    }

    /// Returns the effective `(volume, muted)` pair, falling back to `(1.0, false)`.
    pub fn effective(&self, key: &UserOverrideKey) -> (f32, bool) {
        self.get(key)
            .map(UserLocalOverride::as_tuple)
            .unwrap_or((DEFAULT_USER_VOLUME, false))
    }

    /// Validates and stores an override under the canonicalized `key`.
    pub fn set(&mut self, key: UserOverrideKey, entry: UserLocalOverride) -> Result<()> {
        let canonical = canonical_override_key(&key)?;
        entry.validate()?;
        self.entries.insert(canonical, entry);
        Ok(())
    }

    /// Validates and stores `(volume, muted)` under the canonicalized `key`.
    pub fn set_values(&mut self, key: UserOverrideKey, volume: f32, muted: bool) -> Result<()> {
        let entry = UserLocalOverride::new(volume, muted)?;
        self.set(key, entry)
    }

    /// Resets `key` back to default by removing its persisted override entry.
    pub fn reset(&mut self, key: &UserOverrideKey) -> Option<UserLocalOverride> {
        self.remove(key)
    }

    /// Removes the override entry for `key`, returning the removed value if present.
    pub fn remove(&mut self, key: &UserOverrideKey) -> Option<UserLocalOverride> {
        let canonical = canonical_override_key(key).ok()?;
        self.entries.remove(&canonical)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&UserOverrideKey, &UserLocalOverride)> {
        self.entries.iter()
    }

    /// Parses and validates a versioned TOML overrides store document.
    pub fn from_toml_str(raw: &str, path: &Path) -> Result<LoadedVersioned<Self>> {
        parse_toml_versioned(raw, path, noop_toml_migration)
    }

    /// Loads and validates a versioned TOML overrides store file read-only.
    pub fn load_from_path(path: &Path) -> Result<LoadedVersioned<Self>> {
        load_toml_versioned(path, noop_toml_migration)
    }

    /// Validates and serializes the overrides store as pretty-printed TOML.
    pub fn to_toml_string(&self, path: &Path) -> Result<String> {
        self.validate()?;
        serialize_toml_pretty(self, path)
    }

    /// Atomically saves the overrides store with [`FileSensitivity::Standard`] permissions.
    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        let content = self.to_toml_string(path)?;
        storage::write_atomic(path, content.as_bytes(), FileSensitivity::Standard)
    }
}
