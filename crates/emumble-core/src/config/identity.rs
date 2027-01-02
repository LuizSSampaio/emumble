#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::config::migration::{
    LoadedVersioned, VersionedTomlStore, deserialize_non_null_schema_version,
};
use crate::config::tofu::{normalize_sha1_hex, normalize_sha256_hex};
use crate::config::validation::validate_required_control_free_text;
use crate::config::{CURRENT_SCHEMA_VERSION, ensure_supported_schema_version};
use crate::error::{EmumbleError, Result};
use crate::ids::IdentityId;
use crate::storage::FileSensitivity;
use crate::util::fmt_redacted_opt;

/// On-disk encoding format for a managed client TLS identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityFormat {
    Pem,
    Pkcs12,
}

impl IdentityFormat {
    /// Canonical lowercase filename extension without leading dot (`"pem"` or `"p12"`).
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Pem => "pem",
            Self::Pkcs12 => "p12",
        }
    }
}

/// Returns the managed relative filename `<id>.<ext>` inside `certs_dir`.
pub fn managed_relative_path(id: &IdentityId, format: IdentityFormat) -> PathBuf {
    PathBuf::from(format!("{}.{}", id.as_str(), format.extension()))
}

/// Computes `(sha1_hex, sha256_hex)` lowercase digests for raw identity bytes.
///
/// Tuple order is `(SHA-1 40-hex, SHA-256 64-hex)`.
pub fn compute_fingerprints(data: &[u8]) -> (String, String) {
    let sha1_digest = Sha1::digest(data);
    let sha256_digest = Sha256::digest(data);
    (
        encode_lower_hex(&sha1_digest),
        encode_lower_hex(&sha256_digest),
    )
}

fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn validate_label(raw: &str) -> Result<String> {
    validate_required_control_free_text("identity label", raw)
}

/// Validates that `path` is a portable, strictly relative path without traversal,
/// drive letters, backslashes, alternate data streams, or control characters on
/// both Unix and Windows.
pub fn validate_identity_relative_path(path: &Path) -> Result<PathBuf> {
    let raw = path
        .to_str()
        .ok_or_else(|| EmumbleError::validation("identity relative path must be valid UTF-8"))?;
    if raw.is_empty() {
        return Err(EmumbleError::validation(
            "identity relative path cannot be empty",
        ));
    }
    if raw.chars().any(char::is_control) {
        return Err(EmumbleError::validation(
            "identity relative path cannot contain control characters",
        ));
    }
    if raw.contains('\\') {
        return Err(EmumbleError::validation(format!(
            "identity relative path cannot contain backslashes: {raw:?}"
        )));
    }
    if raw.contains(':') {
        return Err(EmumbleError::validation(format!(
            "identity relative path cannot contain ':': {raw:?}"
        )));
    }
    if raw.starts_with('/') {
        return Err(EmumbleError::validation(format!(
            "identity relative path must be relative: {raw:?}"
        )));
    }

    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => {
                return Err(EmumbleError::validation(format!(
                    "identity relative path contains disallowed component: {raw:?}"
                )));
            }
        }
    }

    for segment in raw.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(EmumbleError::validation(format!(
                "identity relative path contains disallowed segment {segment:?}: {raw:?}"
            )));
        }
        if segment.ends_with(' ') || segment.ends_with('.') {
            return Err(EmumbleError::validation(format!(
                "identity relative path segment cannot end with space or '.': {raw:?}"
            )));
        }
        if is_windows_reserved_device_name(segment) {
            return Err(EmumbleError::validation(format!(
                "identity relative path segment uses reserved Windows device name {segment:?}: {raw:?}"
            )));
        }
    }

    let portable = PathBuf::from(raw);
    if !portable.is_relative() {
        return Err(EmumbleError::validation(format!(
            "identity relative path must remain relative: {raw:?}"
        )));
    }
    Ok(portable)
}

fn is_windows_reserved_device_name(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn path_collision_key(path: &Path) -> String {
    path.to_string_lossy().to_ascii_lowercase()
}

/// Non-secret persisted metadata describing a managed client TLS identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawClientIdentityMeta")]
pub struct ClientIdentityMeta {
    pub id: IdentityId,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub common_name: Option<String>,
    pub sha1_hex: String,
    pub sha256_hex: String,
    pub format: IdentityFormat,
    pub relative_path: PathBuf,
    pub created_at_unix: i64,
    pub has_passphrase: bool,
}

#[derive(Deserialize)]
struct RawClientIdentityMeta {
    id: IdentityId,
    label: String,
    #[serde(default)]
    common_name: Option<String>,
    sha1_hex: String,
    sha256_hex: String,
    format: IdentityFormat,
    relative_path: PathBuf,
    created_at_unix: i64,
    #[serde(default)]
    has_passphrase: bool,
}

impl TryFrom<RawClientIdentityMeta> for ClientIdentityMeta {
    type Error = EmumbleError;

    fn try_from(raw: RawClientIdentityMeta) -> Result<Self> {
        Self {
            id: raw.id,
            label: raw.label,
            common_name: raw.common_name,
            sha1_hex: raw.sha1_hex,
            sha256_hex: raw.sha256_hex,
            format: raw.format,
            relative_path: raw.relative_path,
            created_at_unix: raw.created_at_unix,
            has_passphrase: raw.has_passphrase,
        }
        .normalized()
    }
}

impl ClientIdentityMeta {
    /// Validates label, canonical lowercase fingerprints, and safe relative path.
    pub fn validate(&self) -> Result<()> {
        let _ = validate_label(&self.label)?;
        let normalized_sha1 = normalize_sha1_hex(&self.sha1_hex)?;
        if self.sha1_hex != normalized_sha1 {
            return Err(EmumbleError::validation(
                "identity sha1_hex must be canonical lowercase 40-hex",
            ));
        }
        let normalized_sha256 = normalize_sha256_hex(&self.sha256_hex)?;
        if self.sha256_hex != normalized_sha256 {
            return Err(EmumbleError::validation(
                "identity sha256_hex must be canonical lowercase 64-hex",
            ));
        }
        let _ = validate_identity_relative_path(&self.relative_path)?;
        Ok(())
    }

    fn normalized(self) -> Result<Self> {
        Ok(Self {
            id: self.id,
            label: validate_label(&self.label)?,
            common_name: self.common_name,
            sha1_hex: normalize_sha1_hex(&self.sha1_hex)?,
            sha256_hex: normalize_sha256_hex(&self.sha256_hex)?,
            format: self.format,
            relative_path: validate_identity_relative_path(&self.relative_path)?,
            created_at_unix: self.created_at_unix,
            has_passphrase: self.has_passphrase,
        })
    }
}

/// In-memory wrapper for sensitive private key/certificate bytes and optional passphrase.
///
/// Intentionally does not implement `Serialize` or `Deserialize`, and redacts both
/// raw bytes and passphrase in [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq)]
pub struct IdentityMaterial {
    bytes: Vec<u8>,
    passphrase: Option<String>,
}

impl IdentityMaterial {
    pub fn new(bytes: Vec<u8>, passphrase: Option<String>) -> Result<Self> {
        if bytes.is_empty() {
            return Err(EmumbleError::validation(
                "identity material bytes cannot be empty",
            ));
        }
        Ok(Self { bytes, passphrase })
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn passphrase(&self) -> Option<&str> {
        self.passphrase.as_deref()
    }

    pub fn has_passphrase(&self) -> bool {
        self.passphrase.is_some()
    }

    /// Computes `(sha1_hex, sha256_hex)` digests of the underlying bytes.
    pub fn fingerprints(&self) -> (String, String) {
        compute_fingerprints(&self.bytes)
    }
}

impl fmt::Debug for IdentityMaterial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdentityMaterial")
            .field("bytes_len", &self.bytes.len())
            .field("bytes", &"[REDACTED]")
            .field("passphrase", &fmt_redacted_opt(&self.passphrase))
            .finish()
    }
}

/// Non-serializable import request pairing identity metadata fields with [`IdentityMaterial`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityImportRequest {
    pub id: IdentityId,
    pub label: String,
    pub common_name: Option<String>,
    pub format: IdentityFormat,
    pub material: IdentityMaterial,
    pub created_at_unix: i64,
}

impl IdentityImportRequest {
    /// Derives validated [`ClientIdentityMeta`] using container-byte fingerprints
    /// for persistence in `identities.toml`.
    pub fn to_metadata(&self) -> Result<ClientIdentityMeta> {
        let (sha1_hex, sha256_hex) = self.material.fingerprints();
        self.to_metadata_with_cert_hashes(&sha1_hex, &sha256_hex)
    }

    /// Derives validated [`ClientIdentityMeta`] using explicit leaf X.509 DER
    /// fingerprints (`sha1_hex` 40-hex, `sha256_hex` 64-hex).
    pub fn to_metadata_with_cert_hashes(
        &self,
        sha1_hex: &str,
        sha256_hex: &str,
    ) -> Result<ClientIdentityMeta> {
        let normalized_sha1 = normalize_sha1_hex(sha1_hex)?;
        let normalized_sha256 = normalize_sha256_hex(sha256_hex)?;
        let meta = ClientIdentityMeta {
            id: self.id.clone(),
            label: validate_label(&self.label)?,
            common_name: self.common_name.clone(),
            sha1_hex: normalized_sha1,
            sha256_hex: normalized_sha256,
            format: self.format,
            relative_path: managed_relative_path(&self.id, self.format),
            created_at_unix: self.created_at_unix,
            has_passphrase: self.material.has_passphrase(),
        };
        meta.validate()?;
        Ok(meta)
    }
}

/// Versioned metadata registry for managed client TLS identities.
///
/// This type is pure and performs no filesystem I/O; persistence uses
/// [`Self::save_to_path`] via atomic secret-mode writes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawIdentitiesStore")]
pub struct IdentitiesStore {
    // Declared first so TOML emits `schema_version` before `[[identities]]`.
    schema_version: u32,
    identities: Vec<ClientIdentityMeta>,
}

#[derive(Deserialize)]
struct RawIdentitiesStore {
    #[serde(default, deserialize_with = "deserialize_non_null_schema_version")]
    schema_version: Option<u32>,
    #[serde(default)]
    identities: Vec<ClientIdentityMeta>,
}

impl Default for IdentitiesStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            identities: Vec::new(),
        }
    }
}

impl TryFrom<RawIdentitiesStore> for IdentitiesStore {
    type Error = EmumbleError;

    fn try_from(raw: RawIdentitiesStore) -> Result<Self> {
        ensure_supported_schema_version(raw.schema_version.unwrap_or(0))?;
        let store = Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            identities: raw.identities,
        };
        store.validate()?;
        Ok(store)
    }
}

impl VersionedTomlStore for IdentitiesStore {
    const SENSITIVITY: FileSensitivity = FileSensitivity::Secret;

    fn validate_store(&self) -> Result<()> {
        self.validate()
    }
}

impl IdentitiesStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// Validates schema version, every entry, unique IDs, and ASCII-case-insensitive
    /// unique relative paths.
    pub fn validate(&self) -> Result<()> {
        ensure_supported_schema_version(self.schema_version)?;

        let mut seen_ids = BTreeSet::new();
        let mut seen_paths = BTreeSet::new();
        for meta in &self.identities {
            meta.validate()?;
            if !seen_ids.insert(&meta.id) {
                return Err(EmumbleError::validation(format!(
                    "duplicate identity id '{}'",
                    meta.id
                )));
            }
            let rel_key = path_collision_key(&meta.relative_path);
            if !seen_paths.insert(rel_key) {
                return Err(EmumbleError::validation(format!(
                    "duplicate identity relative_path '{}'",
                    meta.relative_path.display()
                )));
            }
        }
        Ok(())
    }

    /// Normalizes, validates, and appends a new identity metadata record.
    ///
    /// Rejects duplicate IDs or ASCII-case-insensitive relative path collisions
    /// without overwriting the existing entry.
    pub fn add(&mut self, meta: ClientIdentityMeta) -> Result<()> {
        let clean = meta.normalized()?;
        if self.identities.iter().any(|m| m.id == clean.id) {
            return Err(EmumbleError::validation(format!(
                "duplicate identity id '{}'",
                clean.id
            )));
        }
        let new_key = path_collision_key(&clean.relative_path);
        if self
            .identities
            .iter()
            .any(|m| path_collision_key(&m.relative_path) == new_key)
        {
            return Err(EmumbleError::validation(format!(
                "duplicate identity relative_path '{}'",
                clean.relative_path.display()
            )));
        }
        self.identities.push(clean);
        Ok(())
    }

    pub fn get(&self, id: &IdentityId) -> Option<&ClientIdentityMeta> {
        self.identities.iter().find(|m| &m.id == id)
    }

    /// Updates the display label of an existing identity after validating it.
    pub fn update_label(&mut self, id: &IdentityId, label: impl AsRef<str>) -> Result<()> {
        let clean_label = validate_label(label.as_ref())?;
        let entry = self
            .identities
            .iter_mut()
            .find(|m| &m.id == id)
            .ok_or_else(|| EmumbleError::not_found(format!("identity '{id}'")))?;
        entry.label = clean_label;
        Ok(())
    }

    /// Removes an identity by ID while preserving order, returning its metadata.
    pub fn remove(&mut self, id: &IdentityId) -> Option<ClientIdentityMeta> {
        let idx = self.identities.iter().position(|m| &m.id == id)?;
        Some(self.identities.remove(idx))
    }

    /// Removes an identity by ID and returns `(original_index, metadata)` for rollback.
    pub(crate) fn remove_with_index(
        &mut self,
        id: &IdentityId,
    ) -> Option<(usize, ClientIdentityMeta)> {
        let idx = self.identities.iter().position(|m| &m.id == id)?;
        Some((idx, self.identities.remove(idx)))
    }

    /// Restores a previously removed identity record at `idx` (used on save rollback).
    pub(crate) fn restore_at(&mut self, idx: usize, meta: ClientIdentityMeta) {
        let clamped = idx.min(self.identities.len());
        self.identities.insert(clamped, meta);
    }

    pub fn list(&self) -> &[ClientIdentityMeta] {
        &self.identities
    }

    pub fn len(&self) -> usize {
        self.identities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.identities.is_empty()
    }

    /// Purely resolves an identity's managed path under `certs_dir`.
    ///
    /// Re-validates `relative_path` against traversal escapes before joining.
    /// Callers performing disk I/O should also verify symlink containment.
    pub fn resolve_path(&self, certs_dir: &Path, id: &IdentityId) -> Result<PathBuf> {
        let meta = self
            .get(id)
            .ok_or_else(|| EmumbleError::not_found(format!("identity '{id}'")))?;
        let rel = validate_identity_relative_path(&meta.relative_path)?;
        let rel_str = rel.to_str().ok_or_else(|| {
            EmumbleError::validation("identity relative path must be valid UTF-8")
        })?;
        let mut resolved = certs_dir.to_path_buf();
        for segment in rel_str.split('/') {
            resolved.push(segment);
        }
        if !resolved.starts_with(certs_dir) {
            return Err(EmumbleError::validation(format!(
                "resolved identity path escapes certs_dir: '{}'",
                meta.relative_path.display()
            )));
        }
        Ok(resolved)
    }

    /// Parses and validates a versioned TOML identities document without disk I/O.
    pub fn from_toml_str(raw: &str, path: &Path) -> Result<LoadedVersioned<Self>> {
        <Self as VersionedTomlStore>::from_toml_str(raw, path)
    }

    /// Loads and validates a versioned TOML identities file read-only.
    pub fn load_from_path(path: &Path) -> Result<LoadedVersioned<Self>> {
        <Self as VersionedTomlStore>::load_from_path(path)
    }

    /// Validates and serializes the identities registry as pretty-printed TOML.
    pub fn to_toml_string(&self, path: &Path) -> Result<String> {
        <Self as VersionedTomlStore>::to_toml_string(self, path)
    }

    /// Atomically saves the identities registry with [`FileSensitivity::Secret`] permissions.
    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        <Self as VersionedTomlStore>::save_to_path(self, path)
    }
}
