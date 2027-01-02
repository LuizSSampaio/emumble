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
use crate::events::TrustedServerCertSummary;
use crate::ids::ServerEndpointKey;
use crate::storage::FileSensitivity;

const SHA256_HEX_LEN: usize = 64;
const SHA1_HEX_LEN: usize = 40;

/// Normalizes a SHA-256 fingerprint to 64 lowercase ASCII hexadecimal characters.
///
/// Accepts raw lowercase/uppercase hex, byte-pair colon-separated hex (`AA:BB:...`),
/// and ASCII whitespace separators; rejects malformed colons, odd groups, non-hex
/// characters, `-`, `.`, `0x`, non-ASCII whitespace, and wrong lengths.
pub fn normalize_sha256_hex(raw: &str) -> Result<String> {
    normalize_hex_fingerprint(raw, SHA256_HEX_LEN, "SHA-256")
}

/// Normalizes a SHA-1 fingerprint to 40 lowercase ASCII hexadecimal characters.
///
/// Accepts raw lowercase/uppercase hex, byte-pair colon-separated hex (`AA:BB:...`),
/// and ASCII whitespace separators; rejects malformed colons, odd groups, non-hex
/// characters, `-`, `.`, `0x`, non-ASCII whitespace, and wrong lengths.
pub fn normalize_sha1_hex(raw: &str) -> Result<String> {
    normalize_hex_fingerprint(raw, SHA1_HEX_LEN, "SHA-1")
}

fn normalize_hex_fingerprint(
    raw: &str,
    expected_hex_len: usize,
    algo_name: &str,
) -> Result<String> {
    let trimmed = raw.trim_matches(|c: char| c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return Err(EmumbleError::validation(format!(
            "{algo_name} fingerprint cannot be empty"
        )));
    }

    let mut out = String::with_capacity(expected_hex_len);
    let mut seen_hex = false;
    let mut prev_was_colon = false;
    let mut group_hex_len = 0usize;

    for ch in trimmed.chars() {
        if ch.is_ascii_hexdigit() {
            out.push(ch.to_ascii_lowercase());
            seen_hex = true;
            prev_was_colon = false;
            group_hex_len += 1;
        } else if ch == ':' {
            if !seen_hex || prev_was_colon || group_hex_len == 0 || !group_hex_len.is_multiple_of(2)
            {
                return Err(EmumbleError::validation(format!(
                    "malformed colon placement in {algo_name} fingerprint"
                )));
            }
            group_hex_len = 0;
            prev_was_colon = true;
        } else if ch.is_ascii_whitespace() {
            // Preserve `prev_was_colon` so sequences like `: :` are rejected.
        } else {
            return Err(EmumbleError::validation(format!(
                "invalid character {ch:?} in {algo_name} fingerprint"
            )));
        }
    }

    if prev_was_colon {
        return Err(EmumbleError::validation(format!(
            "{algo_name} fingerprint cannot end with ':'"
        )));
    }
    if out.len() != expected_hex_len {
        return Err(EmumbleError::validation(format!(
            "{algo_name} fingerprint must contain exactly {expected_hex_len} hex digits, got {}",
            out.len()
        )));
    }

    Ok(out)
}

/// Pinned TOFU certificate record for a normalized `(host, port)` server endpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawTrustedServerCert")]
pub struct TrustedServerCert {
    pub sha256_hex: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha1_hex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<String>,
    pub first_seen_unix: i64,
    pub last_seen_unix: i64,
}

#[derive(Deserialize)]
struct RawTrustedServerCert {
    sha256_hex: String,
    #[serde(default)]
    sha1_hex: Option<String>,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    issuer: Option<String>,
    #[serde(default)]
    valid_from: Option<String>,
    #[serde(default)]
    valid_until: Option<String>,
    #[serde(default)]
    first_seen_unix: i64,
    #[serde(default)]
    last_seen_unix: i64,
}

impl TryFrom<RawTrustedServerCert> for TrustedServerCert {
    type Error = EmumbleError;

    fn try_from(raw: RawTrustedServerCert) -> Result<Self> {
        Self {
            sha256_hex: raw.sha256_hex,
            sha1_hex: raw.sha1_hex,
            subject: raw.subject,
            issuer: raw.issuer,
            valid_from: raw.valid_from,
            valid_until: raw.valid_until,
            first_seen_unix: raw.first_seen_unix,
            last_seen_unix: raw.last_seen_unix,
        }
        .normalized()
    }
}

impl TrustedServerCert {
    /// Constructs a validated certificate record with `first_seen_unix = last_seen_unix = now_unix`.
    pub fn new(
        sha256_hex: &str,
        sha1_hex: Option<&str>,
        subject: Option<String>,
        issuer: Option<String>,
        valid_from: Option<String>,
        valid_until: Option<String>,
        now_unix: i64,
    ) -> Result<Self> {
        Ok(Self {
            sha256_hex: normalize_sha256_hex(sha256_hex)?,
            sha1_hex: sha1_hex.map(normalize_sha1_hex).transpose()?,
            subject,
            issuer,
            valid_from,
            valid_until,
            first_seen_unix: now_unix,
            last_seen_unix: now_unix,
        })
    }

    /// Converts an event-bus [`TrustedServerCertSummary`] into a validated pinned cert record.
    pub fn from_summary(summary: &TrustedServerCertSummary, now_unix: i64) -> Result<Self> {
        Self::new(
            &summary.sha256_hex,
            summary.sha1_hex.as_deref(),
            summary.subject.clone(),
            summary.issuer.clone(),
            summary.valid_from.clone(),
            summary.valid_until.clone(),
            now_unix,
        )
    }

    /// Projects this pinned record into a lightweight [`TrustedServerCertSummary`].
    pub fn to_summary(&self) -> TrustedServerCertSummary {
        TrustedServerCertSummary {
            sha256_hex: self.sha256_hex.clone(),
            sha1_hex: self.sha1_hex.clone(),
            subject: self.subject.clone(),
            issuer: self.issuer.clone(),
            valid_from: self.valid_from.clone(),
            valid_until: self.valid_until.clone(),
        }
    }

    fn normalized(&self) -> Result<Self> {
        Ok(Self {
            sha256_hex: normalize_sha256_hex(&self.sha256_hex)?,
            sha1_hex: self
                .sha1_hex
                .as_deref()
                .map(normalize_sha1_hex)
                .transpose()?,
            subject: self.subject.clone(),
            issuer: self.issuer.clone(),
            valid_from: self.valid_from.clone(),
            valid_until: self.valid_until.clone(),
            first_seen_unix: self.first_seen_unix,
            last_seen_unix: self.last_seen_unix,
        })
    }
}

/// Result of checking a presented server certificate fingerprint against [`TofuCertStore`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TofuLookup {
    Unknown,
    Matched(TrustedServerCert),
    Mismatch {
        expected: TrustedServerCert,
        actual_sha256: String,
    },
}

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
        serialize_versioned_map(
            serializer,
            "TofuCertStore",
            self.schema_version,
            &self.entries,
        )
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
        ensure_supported_schema_version(raw.schema_version.unwrap_or(0))?;
        let store = Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            entries: raw.entries,
        };
        store.validate()?;
        Ok(store)
    }
}

fn deserialize_unique_endpoints<'de, D>(
    deserializer: D,
) -> std::result::Result<BTreeMap<ServerEndpointKey, TrustedServerCert>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_unique_keyed_map(
        deserializer,
        "TOFU endpoint",
        "a map of server endpoint keys to trusted certificate records",
    )
}

impl VersionedTomlStore for TofuCertStore {
    const SENSITIVITY: FileSensitivity = FileSensitivity::Standard;

    fn validate_store(&self) -> Result<()> {
        self.validate()
    }
}

impl TofuCertStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn validate(&self) -> Result<()> {
        ensure_supported_schema_version(self.schema_version)?;
        for (endpoint, cert) in &self.entries {
            let _ = endpoint.canonicalized()?;
            let _ = cert.normalized()?;
        }
        Ok(())
    }

    /// Checks a presented SHA-256 fingerprint without mutating the store.
    pub fn lookup(&self, endpoint: &ServerEndpointKey, actual_sha256: &str) -> Result<TofuLookup> {
        let key = endpoint.canonicalized()?;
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
        let key = endpoint.canonicalized()?;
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
        let key = endpoint.canonicalized()?;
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
        let key = endpoint.canonicalized()?;
        let normalized = cert.normalized()?;
        Ok(self.entries.insert(key, normalized))
    }

    pub fn remove(&mut self, endpoint: &ServerEndpointKey) -> Option<TrustedServerCert> {
        let key = endpoint.canonicalized().ok()?;
        self.entries.remove(&key)
    }

    pub fn get(&self, endpoint: &ServerEndpointKey) -> Option<&TrustedServerCert> {
        let key = endpoint.canonicalized().ok()?;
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
        <Self as VersionedTomlStore>::from_toml_str(raw, path)
    }

    /// Loads and validates a versioned TOML TOFU store file read-only.
    pub fn load_from_path(path: &Path) -> Result<LoadedVersioned<Self>> {
        <Self as VersionedTomlStore>::load_from_path(path)
    }

    /// Validates and serializes the TOFU store as pretty-printed TOML.
    pub fn to_toml_string(&self, path: &Path) -> Result<String> {
        <Self as VersionedTomlStore>::to_toml_string(self, path)
    }

    /// Atomically saves the TOFU store with [`FileSensitivity::Standard`] permissions.
    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        <Self as VersionedTomlStore>::save_to_path(self, path)
    }
}
