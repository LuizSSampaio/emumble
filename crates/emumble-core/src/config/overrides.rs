use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::config::CURRENT_SCHEMA_VERSION;
use crate::config::migration::{
    LoadedVersioned, deserialize_non_null_schema_version, load_toml_versioned, noop_toml_migration,
    parse_toml_versioned, serialize_toml_pretty,
};
use crate::error::{EmumbleError, Result};
use crate::ids::{ServerId, UserKey, UserOverrideKey};
use crate::storage::{self, FileSensitivity};

pub const MIN_USER_VOLUME: f32 = 0.0;
pub const MAX_USER_VOLUME: f32 = 2.0;
pub const DEFAULT_USER_VOLUME: f32 = 1.0;

fn default_user_volume() -> f32 {
    DEFAULT_USER_VOLUME
}

/// Validates that a per-user volume multiplier is finite and within `0.0..=2.0`.
pub fn validate_user_volume(volume: f32) -> Result<f32> {
    if !volume.is_finite() {
        return Err(EmumbleError::validation(
            "user override volume must be a finite number",
        ));
    }
    if !(MIN_USER_VOLUME..=MAX_USER_VOLUME).contains(&volume) {
        return Err(EmumbleError::validation(format!(
            "user override volume must be in {MIN_USER_VOLUME}..={MAX_USER_VOLUME}, got {volume}"
        )));
    }
    Ok(volume)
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

fn canonical_override_key(key: &UserOverrideKey) -> Result<UserOverrideKey> {
    let server_id = ServerId::parse(key.server_id.as_str())?;
    let user = match &key.user {
        UserKey::CertHash(hash) => UserKey::cert_hash(hash)?,
        UserKey::Name(name) => UserKey::name(name)?,
    };
    Ok(UserOverrideKey::new(server_id, user))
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
    #[serde(default = "default_user_volume")]
    volume: f32,
    #[serde(default)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_validation_clamping_and_defaults() {
        let def = UserLocalOverride::default();
        assert_eq!(def.volume, 1.0);
        assert!(!def.muted);
        assert!(def.is_default());
        assert_eq!(def.as_tuple(), (1.0, false));

        assert!(UserLocalOverride::new(0.0, true).is_ok());
        assert!(UserLocalOverride::new(2.0, false).is_ok());

        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01, 2.01] {
            assert!(UserLocalOverride::new(bad, false).is_err());
        }
        assert!(UserLocalOverride::new_clamped(f32::NAN, false).is_err());
        assert!(UserLocalOverride::new_clamped(f32::INFINITY, false).is_err());
        assert_eq!(
            UserLocalOverride::new_clamped(-1.0, true)
                .expect("clamp low")
                .as_tuple(),
            (0.0, true)
        );
        assert_eq!(
            UserLocalOverride::new_clamped(4.5, false)
                .expect("clamp high")
                .as_tuple(),
            (2.0, false)
        );

        let partial: UserLocalOverride = toml::from_str("muted = true\n").expect("partial");
        assert_eq!(partial.as_tuple(), (1.0, true));

        assert!(toml::from_str::<UserLocalOverride>("volume = nan\n").is_err());
        assert!(toml::from_str::<UserLocalOverride>("volume = inf\n").is_err());
        assert!(toml::from_str::<UserLocalOverride>("volume = 3.0\n").is_err());
    }

    #[test]
    fn store_crud_canonicalization_roundtrip_duplicates_and_migration() {
        let mut store = UserOverridesStore::new();
        assert!(store.is_empty());

        let srv = ServerId::parse("srv-1").expect("srv");
        let k_cert = UserOverrideKey::new(srv.clone(), UserKey::cert_hash("AABBCCDD").expect("h"));
        let k_cert_raw = UserOverrideKey {
            server_id: srv.clone(),
            user: UserKey::CertHash("aabbccdd".to_owned()),
        };
        let k_name =
            UserOverrideKey::new(srv.clone(), UserKey::name("Alice:Mod").expect("name key"));
        let k_name_raw = UserOverrideKey {
            server_id: srv,
            user: UserKey::Name("  Alice:Mod  ".to_owned()),
        };

        assert_eq!(store.effective(&k_cert), (1.0, false));
        assert_eq!(store.get(&k_cert), None);

        store
            .set_values(k_cert_raw, 1.5, true)
            .expect("set cert override");
        assert_eq!(store.len(), 1);
        assert_eq!(store.effective(&k_cert), (1.5, true));

        store
            .set(k_name_raw, UserLocalOverride::new(0.25, false).expect("ok"))
            .expect("set name override");
        assert_eq!(store.effective(&k_name), (0.25, false));

        // Reject NaN without mutating existing entry.
        assert!(store.set_values(k_cert.clone(), f32::NAN, false).is_err());
        assert_eq!(store.effective(&k_cert), (1.5, true));

        // TOML round-trip preserves schema_version ordering and values.
        let toml_text = store
            .to_toml_string(Path::new("user_overrides.toml"))
            .expect("serialize");
        let ver_idx = toml_text
            .find("schema_version = 1")
            .expect("schema_version");
        let entry_idx = toml_text.find("[entries.").expect("entries");
        assert!(ver_idx < entry_idx, "toml_text=\n{toml_text}");

        let decoded =
            UserOverridesStore::from_toml_str(&toml_text, Path::new("user_overrides.toml"))
                .expect("roundtrip");
        assert!(!decoded.migrated);
        assert_eq!(decoded.value, store);

        // JSON round-trip.
        let json_text = serde_json::to_string(&store).expect("json ser");
        let decoded_json: UserOverridesStore = serde_json::from_str(&json_text).expect("json de");
        assert_eq!(decoded_json, store);

        // Exact and normalized duplicates rejected.
        let dup_toml = "schema_version = 1\n[entries.\"srv-1:cert:AABB\"]\nvolume = 1.0\n[entries.\"srv-1:cert:aabb\"]\nvolume = 0.5\n";
        assert!(
            UserOverridesStore::from_toml_str(dup_toml, Path::new("user_overrides.toml")).is_err()
        );
        let dup_name_toml = "schema_version = 1\n[entries.\"srv-1:name: Alice \"]\nvolume = 1.0\n[entries.\"srv-1:name:Alice\"]\nvolume = 0.5\n";
        assert!(
            UserOverridesStore::from_toml_str(dup_name_toml, Path::new("user_overrides.toml"))
                .is_err()
        );
        let dup_json_exact = r#"{"schema_version":1,"entries":{"srv-1:cert:aabb":{"volume":1.0},"srv-1:cert:aabb":{"volume":0.5}}}"#;
        assert!(serde_json::from_str::<UserOverridesStore>(dup_json_exact).is_err());

        // Explicit null schema_version rejected in direct JSON.
        assert!(serde_json::from_str::<UserOverridesStore>(r#"{"schema_version":null}"#).is_err());

        // v0 migration + future version error.
        let v0 = "[entries.\"srv-1:name:Bob\"]\nvolume = 0.5\nmuted = true\nextra = 1\n";
        let migrated = UserOverridesStore::from_toml_str(v0, Path::new("user_overrides.toml"))
            .expect("v0 migrates");
        assert!(migrated.migrated);
        assert_eq!(migrated.source_version, 0);
        assert_eq!(migrated.value.schema_version(), CURRENT_SCHEMA_VERSION);

        assert!(matches!(
            UserOverridesStore::from_toml_str(
                "schema_version = 2\n",
                Path::new("user_overrides.toml")
            ),
            Err(EmumbleError::UnsupportedSchemaVersion {
                found: 2,
                max_supported: CURRENT_SCHEMA_VERSION
            })
        ));

        // Reset restores effective default.
        let removed = store.reset(&k_cert).expect("reset");
        assert_eq!(removed.as_tuple(), (1.5, true));
        assert_eq!(store.get(&k_cert), None);
        assert_eq!(store.effective(&k_cert), (1.0, false));
        assert!(store.remove(&k_cert).is_none());
    }
}
