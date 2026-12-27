use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::model::ClientIdentityMeta;
use super::validation::{path_collision_key, validate_identity_relative_path, validate_label};
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::config::migration::{
    LoadedVersioned, deserialize_non_null_schema_version, noop_toml_migration,
    parse_toml_versioned, serialize_toml_pretty,
};
use crate::error::{EmumbleError, Result};
use crate::ids::IdentityId;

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
