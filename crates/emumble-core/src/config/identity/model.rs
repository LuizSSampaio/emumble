use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::validation::{compute_fingerprints, validate_identity_relative_path, validate_label};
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

    pub(super) fn normalized(self) -> Result<Self> {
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
