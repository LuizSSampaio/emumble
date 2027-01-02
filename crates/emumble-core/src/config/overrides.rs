#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::config::migration::{
    LoadedVersioned, VersionedTomlStore, deserialize_non_null_schema_version,
    deserialize_unique_keyed_map, serialize_versioned_map,
};
use crate::config::{CURRENT_SCHEMA_VERSION, ensure_supported_schema_version};
use crate::error::{EmumbleError, Result};
use crate::ids::UserOverrideKey;
use crate::storage::FileSensitivity;
use crate::util::validate_gain;

pub const MIN_USER_VOLUME: f32 = 0.0;
pub const MAX_USER_VOLUME: f32 = 2.0;
pub const DEFAULT_USER_VOLUME: f32 = 1.0;

/// Validates that a per-user volume multiplier is finite and within `0.0..=2.0`.
pub fn validate_user_volume(volume: f32) -> Result<f32> {
    validate_gain(
        "user override volume",
        volume,
        MIN_USER_VOLUME,
        MAX_USER_VOLUME,
    )
}

/// Rejects non-finite volume values and clamps finite values into `0.0..=2.0`.
pub fn clamp_user_volume(volume: f32) -> Result<f32> {
    if !volume.is_finite() {
        return Err(EmumbleError::validation(
            "user override volume must be a finite number",
        ));
    }
    Ok(volume.clamp(MIN_USER_VOLUME, MAX_USER_VOLUME))
}

/// Local volume multiplier and mute preference for a remote user on a server.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawUserLocalOverride")]
pub struct UserLocalOverride {
    pub volume: f32,
    pub muted: bool,
}

#[derive(Deserialize)]
#[serde(default)]
struct RawUserLocalOverride {
    volume: f32,
    muted: bool,
}

impl Default for RawUserLocalOverride {
    fn default() -> Self {
        Self {
            volume: DEFAULT_USER_VOLUME,
            muted: false,
        }
    }
}

impl Default for UserLocalOverride {
    fn default() -> Self {
        Self {
            volume: DEFAULT_USER_VOLUME,
            muted: false,
        }
    }
}

impl TryFrom<RawUserLocalOverride> for UserLocalOverride {
    type Error = EmumbleError;

    fn try_from(raw: RawUserLocalOverride) -> Result<Self> {
        Self::new(raw.volume, raw.muted)
    }
}

impl UserLocalOverride {
    /// Creates a validated override, rejecting `NaN`, `±inf`, or values outside `0.0..=2.0`.
    pub fn new(volume: f32, muted: bool) -> Result<Self> {
        Ok(Self {
            volume: validate_user_volume(volume)?,
            muted,
        })
    }

    /// Creates an override by rejecting non-finite floats and clamping finite values to `0.0..=2.0`.
    pub fn new_clamped(volume: f32, muted: bool) -> Result<Self> {
        Ok(Self {
            volume: clamp_user_volume(volume)?,
            muted,
        })
    }

    pub fn validate(&self) -> Result<()> {
        validate_user_volume(self.volume)?;
        Ok(())
    }

    pub fn is_default(&self) -> bool {
        self.volume == DEFAULT_USER_VOLUME && !self.muted
    }

    pub fn as_tuple(&self) -> (f32, bool) {
        (self.volume, self.muted)
    }
}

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
        serialize_versioned_map(
            serializer,
            "UserOverridesStore",
            self.schema_version,
            &self.entries,
        )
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
        ensure_supported_schema_version(raw.schema_version.unwrap_or(0))?;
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
    deserialize_unique_keyed_map(
        deserializer,
        "user override",
        "a map of user override keys to local override entries",
    )
}

impl VersionedTomlStore for UserOverridesStore {
    const SENSITIVITY: FileSensitivity = FileSensitivity::Standard;

    fn validate_store(&self) -> Result<()> {
        self.validate()
    }
}

impl UserOverridesStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn validate(&self) -> Result<()> {
        ensure_supported_schema_version(self.schema_version)?;
        for (key, entry) in &self.entries {
            let _ = key.canonicalized()?;
            entry.validate()?;
        }
        Ok(())
    }

    pub fn get(&self, key: &UserOverrideKey) -> Option<&UserLocalOverride> {
        let canonical = key.canonicalized().ok()?;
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
        let canonical = key.canonicalized()?;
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
        let canonical = key.canonicalized().ok()?;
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
        <Self as VersionedTomlStore>::from_toml_str(raw, path)
    }

    /// Loads and validates a versioned TOML overrides store file read-only.
    pub fn load_from_path(path: &Path) -> Result<LoadedVersioned<Self>> {
        <Self as VersionedTomlStore>::load_from_path(path)
    }

    /// Validates and serializes the overrides store as pretty-printed TOML.
    pub fn to_toml_string(&self, path: &Path) -> Result<String> {
        <Self as VersionedTomlStore>::to_toml_string(self, path)
    }

    /// Atomically saves the overrides store with [`FileSensitivity::Standard`] permissions.
    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        <Self as VersionedTomlStore>::save_to_path(self, path)
    }
}
