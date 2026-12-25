use std::collections::BTreeSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::config::CURRENT_SCHEMA_VERSION;
use crate::config::migration::{
    LoadedVersioned, noop_toml_migration, parse_toml_versioned, serialize_toml_pretty,
};
use crate::config::tofu::{normalize_sha1_hex, normalize_sha256_hex};
use crate::error::{EmumbleError, Result};
use crate::ids::IdentityId;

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
    if raw.chars().any(char::is_control) {
        return Err(EmumbleError::validation(
            "identity label cannot contain control characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(EmumbleError::validation("identity label cannot be empty"));
    }
    Ok(trimmed.to_owned())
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

/// Non-secret persisted metadata describing a managed client TLS identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawClientIdentityMeta")]
pub struct ClientIdentityMeta {
    pub id: IdentityId,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub common_name: Option<String>,
    pub sha1_hex: String,
    pub sha256_hex: String,
    pub format: IdentityFormat,
    pub relative_path: PathBuf,
    pub created_at_unix: i64,
    #[serde(default)]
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
        Ok(Self {
            id: raw.id,
            label: validate_label(&raw.label)?,
            common_name: raw.common_name,
            sha1_hex: normalize_sha1_hex(&raw.sha1_hex)?,
            sha256_hex: normalize_sha256_hex(&raw.sha256_hex)?,
            format: raw.format,
            relative_path: validate_identity_relative_path(&raw.relative_path)?,
            created_at_unix: raw.created_at_unix,
            has_passphrase: raw.has_passphrase,
        })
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
            .field(
                "passphrase",
                &self.passphrase.as_ref().map(|_| "[REDACTED]"),
            )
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
    /// Derives validated [`ClientIdentityMeta`] for persistence in `identities.toml`.
    pub fn to_metadata(&self) -> Result<ClientIdentityMeta> {
        let (sha1_hex, sha256_hex) = self.material.fingerprints();
        let meta = ClientIdentityMeta {
            id: self.id.clone(),
            label: validate_label(&self.label)?,
            common_name: self.common_name.clone(),
            sha1_hex,
            sha256_hex,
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
/// This type is pure and performs no filesystem I/O; callers persist it atomically
/// using `storage::write_atomic`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawIdentitiesStore")]
pub struct IdentitiesStore {
    // Declared first so TOML emits `schema_version` before `[[identities]]`.
    pub schema_version: u32,
    pub identities: Vec<ClientIdentityMeta>,
}

/// Type alias matching the on-disk file terminology.
pub type IdentitiesFile = IdentitiesStore;

#[derive(Deserialize)]
struct RawIdentitiesStore {
    #[serde(default)]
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
        let version = raw.schema_version.unwrap_or(0);
        if version > CURRENT_SCHEMA_VERSION {
            return Err(EmumbleError::UnsupportedSchemaVersion {
                found: version,
                max_supported: CURRENT_SCHEMA_VERSION,
            });
        }
        let store = Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            identities: raw.identities,
        };
        store.validate()?;
        Ok(store)
    }
}

fn path_collision_key(path: &Path) -> String {
    path.to_string_lossy().to_ascii_lowercase()
}

impl IdentitiesStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates schema version, every entry, unique IDs, and ASCII-case-insensitive
    /// unique relative paths.
    pub fn validate(&self) -> Result<()> {
        if self.schema_version > CURRENT_SCHEMA_VERSION {
            return Err(EmumbleError::UnsupportedSchemaVersion {
                found: self.schema_version,
                max_supported: CURRENT_SCHEMA_VERSION,
            });
        }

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
        parse_toml_versioned(raw, path, noop_toml_migration)
    }

    /// Validates and serializes the identities registry as pretty-printed TOML.
    pub fn to_toml_string(&self, path: &Path) -> Result<String> {
        self.validate()?;
        serialize_toml_pretty(self, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_format_serde_and_extensions() {
        assert_eq!(IdentityFormat::Pem.extension(), "pem");
        assert_eq!(IdentityFormat::Pkcs12.extension(), "p12");
        assert_eq!(
            serde_json::to_string(&IdentityFormat::Pem).expect("ser pem"),
            "\"pem\""
        );
        assert_eq!(
            serde_json::to_string(&IdentityFormat::Pkcs12).expect("ser pkcs12"),
            "\"pkcs12\""
        );
        assert_eq!(
            serde_json::from_str::<IdentityFormat>("\"pem\"").expect("de pem"),
            IdentityFormat::Pem
        );
        assert_eq!(
            serde_json::from_str::<IdentityFormat>("\"pkcs12\"").expect("de pkcs12"),
            IdentityFormat::Pkcs12
        );

        let id = IdentityId::parse("main-cert").expect("id");
        assert_eq!(
            managed_relative_path(&id, IdentityFormat::Pem),
            PathBuf::from("main-cert.pem")
        );
        assert_eq!(
            managed_relative_path(&id, IdentityFormat::Pkcs12),
            PathBuf::from("main-cert.p12")
        );
    }

    #[test]
    fn compute_fingerprints_matches_nist_vectors_and_tuple_order() {
        let (empty_sha1, empty_sha256) = compute_fingerprints(b"");
        assert_eq!(empty_sha1, "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(
            empty_sha256,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );

        let (abc_sha1, abc_sha256) = compute_fingerprints(b"abc");
        assert_eq!(abc_sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            abc_sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn validate_identity_relative_path_blocks_unix_and_windows_escapes() {
        for valid in [
            "desktop-main.pem",
            "hardware-1.p12",
            "nested/cert.pem",
            "console.pem",
            "null.pem",
            "com10.pem",
            "lpt0.p12",
        ] {
            assert_eq!(
                validate_identity_relative_path(Path::new(valid)).expect("valid path"),
                PathBuf::from(valid),
                "valid={valid:?}"
            );
        }

        let blocked = [
            "../",
            "../evil.pem",
            "/etc/passwd",
            "//server/share/cert.pem",
            "a/../../b",
            "a/../b",
            r"C:\evil.pem",
            "C:/evil.pem",
            "C:evil.pem",
            r"..\evil.pem",
            r"a\..\b.pem",
            r"\etc\passwd",
            r"\\server\share\cert.pem",
            "",
            ".",
            "./cert.pem",
            "a//b.pem",
            "dir/",
            "cert\0.pem",
            "cert\n.pem",
            "cert.pem:ads",
            ".. /evil.pem",
            ".. .",
            "id-one.pem.",
            "id-one.pem ",
            "nested /cert.pem",
            "nested./cert.pem",
            "CON",
            "con.pem",
            "PRN.p12",
            "aux",
            "NUL.foo.pem",
            "COM1",
            "com9.pem",
            "LPT1.p12",
            "lpt9",
            "dir/nul.pem",
            "dir/CON.tar.pem",
        ];

        for bad in blocked {
            assert!(
                validate_identity_relative_path(Path::new(bad)).is_err(),
                "expected rejection for {bad:?}"
            );
        }
    }

    #[test]
    fn material_and_import_request_redact_debug_and_build_metadata() {
        assert!(matches!(
            IdentityMaterial::new(Vec::new(), None),
            Err(EmumbleError::Validation(_))
        ));

        let secret_bytes = b"BEGIN-SUPER-SECRET-PRIVATE-KEY".to_vec();
        let secret_pass = "hunter2-passphrase".to_owned();
        let material = IdentityMaterial::new(secret_bytes.clone(), Some(secret_pass.clone()))
            .expect("valid material");
        assert_eq!(material.as_bytes(), secret_bytes.as_slice());
        assert_eq!(material.len(), secret_bytes.len());
        assert!(!material.is_empty());
        assert_eq!(material.passphrase(), Some(secret_pass.as_str()));
        assert!(material.has_passphrase());

        let req = IdentityImportRequest {
            id: IdentityId::parse("desktop-1").expect("id"),
            label: "  Desktop Identity  ".to_owned(),
            common_name: Some("alice".to_owned()),
            format: IdentityFormat::Pkcs12,
            material: material.clone(),
            created_at_unix: 1_700_000_000,
        };

        for rendered in [format!("{material:?}"), format!("{req:?}")] {
            assert!(!rendered.contains("SUPER-SECRET-PRIVATE-KEY"));
            assert!(!rendered.contains("hunter2-passphrase"));
            assert!(rendered.contains("[REDACTED]"));
        }

        let meta = req.to_metadata().expect("to_metadata");
        let (exp_sha1, exp_sha256) = compute_fingerprints(&secret_bytes);
        assert_eq!(meta.label, "Desktop Identity");
        assert_eq!(meta.common_name.as_deref(), Some("alice"));
        assert_eq!(meta.sha1_hex, exp_sha1);
        assert_eq!(meta.sha256_hex, exp_sha256);
        assert_eq!(meta.format, IdentityFormat::Pkcs12);
        assert_eq!(meta.relative_path, PathBuf::from("desktop-1.p12"));
        assert_eq!(meta.created_at_unix, 1_700_000_000);
        assert!(meta.has_passphrase);

        let no_pass = IdentityMaterial::new(b"cert".to_vec(), None).expect("no pass");
        assert!(!no_pass.has_passphrase());
        assert_eq!(no_pass.passphrase(), None);
        assert_eq!(no_pass.into_bytes(), b"cert".to_vec());
    }

    #[test]
    fn identities_store_serde_duplicates_crud_and_resolve_path() {
        let mut store = IdentitiesStore::new();
        let id1 = IdentityId::parse("id-one").expect("id1");
        let id2 = IdentityId::parse("id-two").expect("id2");
        let (sha1, sha256) = compute_fingerprints(b"key-one");

        let meta1 = ClientIdentityMeta {
            id: id1.clone(),
            label: "Primary".to_owned(),
            common_name: Some("CN=Alice".to_owned()),
            sha1_hex: sha1.to_ascii_uppercase(),
            sha256_hex: sha256.to_ascii_uppercase(),
            format: IdentityFormat::Pem,
            relative_path: PathBuf::from("id-one.pem"),
            created_at_unix: 100,
            has_passphrase: false,
        };
        store.add(meta1).expect("add normalized meta1");
        assert_eq!(store.get(&id1).expect("get id1").sha1_hex, sha1);
        assert_eq!(store.get(&id1).expect("get id1").sha256_hex, sha256);

        // Duplicate id rejected.
        let dup_id = ClientIdentityMeta {
            id: id1.clone(),
            label: "Dup".to_owned(),
            common_name: None,
            sha1_hex: sha1.clone(),
            sha256_hex: sha256.clone(),
            format: IdentityFormat::Pkcs12,
            relative_path: PathBuf::from("different.p12"),
            created_at_unix: 101,
            has_passphrase: false,
        };
        assert!(matches!(
            store.add(dup_id),
            Err(EmumbleError::Validation(_))
        ));

        // Case-insensitive duplicate relative_path rejected.
        let dup_path = ClientIdentityMeta {
            id: id2.clone(),
            label: "Collision".to_owned(),
            common_name: None,
            sha1_hex: sha1.clone(),
            sha256_hex: sha256.clone(),
            format: IdentityFormat::Pem,
            relative_path: PathBuf::from("ID-ONE.PEM"),
            created_at_unix: 102,
            has_passphrase: false,
        };
        assert!(matches!(
            store.add(dup_path),
            Err(EmumbleError::Validation(_))
        ));
        assert_eq!(store.len(), 1);

        let meta2 = ClientIdentityMeta {
            id: id2.clone(),
            label: "Backup".to_owned(),
            common_name: None,
            sha1_hex: sha1.clone(),
            sha256_hex: sha256.clone(),
            format: IdentityFormat::Pkcs12,
            relative_path: PathBuf::from("id-two.p12"),
            created_at_unix: 103,
            has_passphrase: true,
        };
        store.add(meta2).expect("add meta2");

        // TOML & JSON round-trip and ordering.
        let toml_text = store
            .to_toml_string(Path::new("identities.toml"))
            .expect("serialize identities");
        let ver_idx = toml_text
            .find("schema_version = 1")
            .expect("schema_version");
        let id_idx = toml_text.find("[[identities]]").expect("identities table");
        assert!(ver_idx < id_idx, "toml_text=\n{toml_text}");

        let loaded = IdentitiesStore::from_toml_str(&toml_text, Path::new("identities.toml"))
            .expect("deserialize identities");
        assert!(!loaded.migrated);
        assert_eq!(loaded.value, store);

        let json_text = serde_json::to_string(&store).expect("json serialize");
        let json_decoded: IdentitiesFile = serde_json::from_str(&json_text).expect("json decode");
        assert_eq!(json_decoded, store);

        // Empty round-trip & v0 migration & future version rejection.
        let empty = IdentitiesStore::new();
        let empty_toml = empty
            .to_toml_string(Path::new("identities.toml"))
            .expect("empty toml");
        let empty_loaded =
            IdentitiesStore::from_toml_str(&empty_toml, Path::new("identities.toml"))
                .expect("empty load");
        assert!(empty_loaded.value.is_empty());

        let v0 = format!(
            "[[identities]]\nid = \"old-id\"\nlabel = \"Old\"\nsha1_hex = \"{sha1}\"\nsha256_hex = \"{sha256}\"\nformat = \"pem\"\nrelative_path = \"old-id.pem\"\ncreated_at_unix = 1\nextra_future = true\n"
        );
        let migrated =
            IdentitiesStore::from_toml_str(&v0, Path::new("identities.toml")).expect("v0 migrates");
        assert!(migrated.migrated);
        assert_eq!(migrated.source_version, 0);
        assert_eq!(migrated.value.schema_version, CURRENT_SCHEMA_VERSION);

        assert!(matches!(
            IdentitiesStore::from_toml_str("schema_version = 2\n", Path::new("identities.toml")),
            Err(EmumbleError::UnsupportedSchemaVersion {
                found: 2,
                max_supported: CURRENT_SCHEMA_VERSION
            })
        ));

        // Duplicate id and case-insensitive path rejected on deserialization too.
        let dup_toml = format!(
            "schema_version = 1\n[[identities]]\nid = \"a\"\nlabel = \"A\"\nsha1_hex = \"{sha1}\"\nsha256_hex = \"{sha256}\"\nformat = \"pem\"\nrelative_path = \"Cert.pem\"\ncreated_at_unix = 1\n[[identities]]\nid = \"b\"\nlabel = \"B\"\nsha1_hex = \"{sha1}\"\nsha256_hex = \"{sha256}\"\nformat = \"pem\"\nrelative_path = \"cert.pem\"\ncreated_at_unix = 2\n"
        );
        assert!(IdentitiesStore::from_toml_str(&dup_toml, Path::new("identities.toml")).is_err());

        // update_label, resolve_path, and remove.
        store
            .update_label(&id1, "  Renamed  ")
            .expect("update_label");
        assert_eq!(store.get(&id1).expect("id1").label, "Renamed");
        assert!(store.update_label(&id1, "   ").is_err());
        assert!(store.update_label(&id1, "bad\nlabel").is_err());
        let missing = IdentityId::parse("missing").expect("missing");
        assert!(matches!(
            store.update_label(&missing, "X"),
            Err(EmumbleError::NotFound(_))
        ));

        let certs_dir = Path::new("/tmp/emumble-certs");
        assert_eq!(
            store.resolve_path(certs_dir, &id1).expect("resolve_path"),
            certs_dir.join("id-one.pem")
        );
        assert!(matches!(
            store.resolve_path(certs_dir, &missing),
            Err(EmumbleError::NotFound(_))
        ));

        // Mutating relative_path directly to an escape is caught by validate() and resolve_path().
        store.identities[0].relative_path = PathBuf::from("../escape.pem");
        assert!(store.validate().is_err());
        assert!(store.resolve_path(certs_dir, &id1).is_err());

        let removed = store.remove(&id1).expect("remove id1");
        assert_eq!(removed.id, id1);
        assert_eq!(store.list().len(), 1);
        assert!(store.remove(&id1).is_none());
    }
}
