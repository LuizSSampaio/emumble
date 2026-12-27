use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::fingerprint::{canonical_endpoint, normalize_sha256_hex};
use super::model::{TofuLookup, TrustedServerCert};
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::config::migration::{
    LoadedVersioned, deserialize_non_null_schema_version, load_toml_versioned, noop_toml_migration,
    parse_toml_versioned, serialize_toml_pretty,
};
use crate::error::{EmumbleError, Result};
use crate::ids::ServerEndpointKey;
use crate::storage::{self, FileSensitivity};

/// Versioned Trust-On-First-Use certificate store keyed by normalized [`ServerEndpointKey`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawTofuCertStore")]
pub struct TofuCertStore {
    schema_version: u32,
    entries: BTreeMap<ServerEndpointKey, TrustedServerCert>,
}

impl Default for TofuCertStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

impl Serialize for TofuCertStore {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        // Serialize scalar `schema_version` before `entries` to satisfy TOML 0.8 ordering rules.
        let wire_entries: BTreeMap<String, &TrustedServerCert> = self
            .entries
            .iter()
            .map(|(endpoint, cert)| (endpoint.to_string(), cert))
            .collect();
        let mut state = serializer.serialize_struct("TofuCertStore", 2)?;
        state.serialize_field("schema_version", &self.schema_version)?;
        state.serialize_field("entries", &wire_entries)?;
        state.end()
    }
}

#[derive(Deserialize)]
struct RawTofuCertStore {
    #[serde(default, deserialize_with = "deserialize_non_null_schema_version")]
    schema_version: Option<u32>,
    #[serde(default, deserialize_with = "deserialize_unique_endpoints")]
    entries: BTreeMap<ServerEndpointKey, TrustedServerCert>,
}

impl TryFrom<RawTofuCertStore> for TofuCertStore {
    type Error = EmumbleError;

    fn try_from(raw: RawTofuCertStore) -> Result<Self> {
        let version = raw.schema_version.unwrap_or(0);
        if version > CURRENT_SCHEMA_VERSION {
            return Err(EmumbleError::UnsupportedSchemaVersion {
                found: version,
                max_supported: CURRENT_SCHEMA_VERSION,
            });
        }
        Ok(Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            entries: raw.entries,
        })
    }
}

fn deserialize_unique_endpoints<'de, D>(
    deserializer: D,
) -> std::result::Result<BTreeMap<ServerEndpointKey, TrustedServerCert>, D::Error>
where
    D: Deserializer<'de>,
{
    struct UniqueEndpointsVisitor;

    impl<'de> Visitor<'de> for UniqueEndpointsVisitor {
        type Value = BTreeMap<ServerEndpointKey, TrustedServerCert>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a map of server endpoint keys to trusted certificate records")
        }

        fn visit_map<A>(self, mut access: A) -> std::result::Result<Self::Value, A::Error>
        where
            A: MapAccess<'de>,
        {
            let mut map = BTreeMap::new();
            while let Some((raw_key, cert)) = access.next_entry::<String, TrustedServerCert>()? {
                let key = raw_key
                    .parse::<ServerEndpointKey>()
                    .map_err(de::Error::custom)?;
                if map.contains_key(&key) {
                    return Err(de::Error::custom(format!(
                        "duplicate normalized TOFU endpoint key '{key}' (from {raw_key:?})"
                    )));
                }
                map.insert(key, cert);
            }
            Ok(map)
        }
    }

    deserializer.deserialize_map(UniqueEndpointsVisitor)
}

impl TofuCertStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// Checks a presented SHA-256 fingerprint without mutating the store.
    pub fn lookup(&self, endpoint: &ServerEndpointKey, actual_sha256: &str) -> Result<TofuLookup> {
        let key = canonical_endpoint(endpoint)?;
        let normalized_actual = normalize_sha256_hex(actual_sha256)?;
        match self.entries.get(&key) {
            None => Ok(TofuLookup::Unknown),
            Some(expected) if expected.sha256_hex == normalized_actual => {
                Ok(TofuLookup::Matched(expected.clone()))
            }
            Some(expected) => Ok(TofuLookup::Mismatch {
                expected: expected.clone(),
                actual_sha256: normalized_actual,
            }),
        }
    }

    /// Pins a newly trusted server certificate.
    ///
    /// Never overwrites a mismatched fingerprint: returns [`EmumbleError::Validation`]
    /// if the endpoint is already pinned to a different SHA-256 hash. Calling this with
    /// the same SHA-256 hash is idempotent, preserving `first_seen_unix` and advancing
    /// `last_seen_unix` to `max(existing.last_seen_unix, cert.last_seen_unix)`.
    pub fn trust_new(
        &mut self,
        endpoint: ServerEndpointKey,
        cert: TrustedServerCert,
    ) -> Result<()> {
        let key = canonical_endpoint(&endpoint)?;
        let normalized = cert.normalized()?;

        if let Some(existing) = self.entries.get_mut(&key) {
            if existing.sha256_hex != normalized.sha256_hex {
                return Err(EmumbleError::validation(format!(
                    "refusing to overwrite mismatched TOFU certificate for '{key}'"
                )));
            }
            existing.last_seen_unix = existing.last_seen_unix.max(normalized.last_seen_unix);
            return Ok(());
        }

        self.entries.insert(key, normalized);
        Ok(())
    }

    /// Updates `last_seen_unix` for an already-pinned endpoint, preserving `first_seen_unix`.
    pub fn touch_last_seen(
        &mut self,
        endpoint: &ServerEndpointKey,
        seen_at_unix: i64,
    ) -> Result<()> {
        let key = canonical_endpoint(endpoint)?;
        let entry = self
            .entries
            .get_mut(&key)
            .ok_or_else(|| EmumbleError::not_found(format!("trusted certificate for '{key}'")))?;
        entry.last_seen_unix = seen_at_unix;
        Ok(())
    }

    /// Explicitly replaces (or inserts) the trusted certificate for `endpoint`,
    /// returning the previously pinned record if present.
    pub fn replace_trusted(
        &mut self,
        endpoint: ServerEndpointKey,
        cert: TrustedServerCert,
    ) -> Result<Option<TrustedServerCert>> {
        let key = canonical_endpoint(&endpoint)?;
        let normalized = cert.normalized()?;
        Ok(self.entries.insert(key, normalized))
    }

    pub fn remove(&mut self, endpoint: &ServerEndpointKey) -> Option<TrustedServerCert> {
        let key = canonical_endpoint(endpoint).ok()?;
        self.entries.remove(&key)
    }

    pub fn get(&self, endpoint: &ServerEndpointKey) -> Option<&TrustedServerCert> {
        let key = canonical_endpoint(endpoint).ok()?;
        self.entries.get(&key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ServerEndpointKey, &TrustedServerCert)> {
        self.entries.iter()
    }

    /// Parses and validates a versioned TOML TOFU store document.
    pub fn from_toml_str(raw: &str, path: &Path) -> Result<LoadedVersioned<Self>> {
        parse_toml_versioned(raw, path, noop_toml_migration)
    }

    /// Loads and validates a versioned TOML TOFU store file read-only.
    pub fn load_from_path(path: &Path) -> Result<LoadedVersioned<Self>> {
        load_toml_versioned(path, noop_toml_migration)
    }

    /// Serializes the TOFU store as pretty-printed TOML.
    pub fn to_toml_string(&self, path: &Path) -> Result<String> {
        serialize_toml_pretty(self, path)
    }

    /// Atomically saves the TOFU store with [`FileSensitivity::Standard`] permissions.
    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        let content = self.to_toml_string(path)?;
        storage::write_atomic(path, content.as_bytes(), FileSensitivity::Standard)
    }
}
