use std::io;
use std::path::{Path, PathBuf};

use super::ConfigStore;
use crate::config::{ClientIdentityMeta, IdentityImportRequest, validate_identity_relative_path};
use crate::error::{EmumbleError, Result};
use crate::ids::IdentityId;
use crate::storage::{self, FileSensitivity};

// -----------------------------------------------------------------------
// Managed Client Identities (F14)
// -----------------------------------------------------------------------

impl ConfigStore {
    pub fn identities(&self) -> &[ClientIdentityMeta] {
        self.identities.list()
    }

    pub fn identity(&self, id: &IdentityId) -> Option<&ClientIdentityMeta> {
        self.identities.get(id)
    }

    pub fn identity_path(&self, id: &IdentityId) -> Result<PathBuf> {
        self.identities.resolve_path(&self.paths.certs_dir, id)
    }

    /// Imports a managed client identity by writing secret material atomically
    /// with mode `0o600` inside `certs_dir` (`0o700` on Unix) and persisting
    /// `identities.toml`. Rolls back the written file if metadata persistence fails.
    pub fn import_identity(&mut self, req: IdentityImportRequest) -> Result<ClientIdentityMeta> {
        self.require_persistent_identity_store()?;
        let meta = req.to_metadata()?;
        self.import_identity_inner(meta, req.material.as_bytes())
    }

    /// Imports a managed client identity using explicit leaf X.509 DER fingerprints
    /// (`sha1_hex` 40-hex, `sha256_hex` 64-hex) so `.pem` and `.p12` conversions
    /// preserve the same leaf-certificate identity hash.
    pub fn import_identity_with_cert_hashes(
        &mut self,
        req: IdentityImportRequest,
        sha1_hex: &str,
        sha256_hex: &str,
    ) -> Result<ClientIdentityMeta> {
        self.require_persistent_identity_store()?;
        let meta = req.to_metadata_with_cert_hashes(sha1_hex, sha256_hex)?;
        self.import_identity_inner(meta, req.material.as_bytes())
    }

    fn require_persistent_identity_store(&self) -> Result<()> {
        if !self.persist_to_disk {
            return Err(EmumbleError::validation(
                "cannot manage client identity files without a persistent configuration store",
            ));
        }
        Ok(())
    }

    fn import_identity_inner(
        &mut self,
        meta: ClientIdentityMeta,
        bytes: &[u8],
    ) -> Result<ClientIdentityMeta> {
        let mut preview = self.identities.clone();
        preview.add(meta.clone())?;

        let dest = preview.resolve_path(&self.paths.certs_dir, &meta.id)?;
        ensure_no_symlinks_under(&self.paths.certs_dir, &meta.relative_path, &dest)?;

        storage::write_atomic(&dest, bytes, FileSensitivity::Secret)?;

        if let Err(err) = self.identities.add(meta.clone()) {
            let _ = std::fs::remove_file(&dest);
            return Err(err);
        }

        if let Err(err) = self.save_identities() {
            let _ = self.identities.remove(&meta.id);
            let _ = std::fs::remove_file(&dest);
            return Err(err);
        }

        Ok(meta)
    }

    /// Registers identity metadata without writing certificate bytes to disk.
    pub fn register_identity(&mut self, meta: ClientIdentityMeta) -> Result<()> {
        self.identities.add(meta)
    }

    /// Reads managed identity certificate bytes after verifying path and symlink containment.
    pub fn read_identity_bytes(&self, id: &IdentityId) -> Result<Vec<u8>> {
        self.require_persistent_identity_store()?;
        let meta = self
            .identities
            .get(id)
            .ok_or_else(|| EmumbleError::not_found(format!("identity '{id}'")))?;
        let dest = self.identities.resolve_path(&self.paths.certs_dir, id)?;
        ensure_no_symlinks_under(&self.paths.certs_dir, &meta.relative_path, &dest)?;
        std::fs::read(&dest).map_err(|err| EmumbleError::storage_io(&dest, err))
    }

    pub fn rename_identity(&mut self, id: &IdentityId, new_label: &str) -> Result<()> {
        self.identities.update_label(id, new_label)
    }

    /// Removes an identity's metadata, saves `identities.toml`, and deletes its managed
    /// certificate file inside `certs_dir` (ignoring `NotFound`).
    pub fn remove_identity(&mut self, id: &IdentityId) -> Result<ClientIdentityMeta> {
        self.require_persistent_identity_store()?;
        let meta = self
            .identities
            .get(id)
            .ok_or_else(|| EmumbleError::not_found(format!("identity '{id}'")))?
            .clone();
        let dest = self.identities.resolve_path(&self.paths.certs_dir, id)?;
        ensure_no_symlinks_under(&self.paths.certs_dir, &meta.relative_path, &dest)?;

        let (idx, removed) = self
            .identities
            .remove_with_index(id)
            .ok_or_else(|| EmumbleError::not_found(format!("identity '{id}'")))?;

        if let Err(err) = self.save_identities() {
            self.identities.restore_at(idx, removed);
            return Err(err);
        }

        match std::fs::remove_file(&dest) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(EmumbleError::storage_io(&dest, err)),
        }

        Ok(removed)
    }
}

/// Ensures neither `certs_dir` nor any segment below it up to `resolved` is a symlink.
fn ensure_no_symlinks_under(certs_dir: &Path, relative_path: &Path, resolved: &Path) -> Result<()> {
    let rel = validate_identity_relative_path(relative_path)?;
    let rel_str = rel
        .to_str()
        .ok_or_else(|| EmumbleError::validation("identity relative path must be valid UTF-8"))?;

    if !resolved.starts_with(certs_dir) {
        return Err(EmumbleError::validation(format!(
            "resolved identity path escapes certs_dir: '{}'",
            relative_path.display()
        )));
    }

    if let Ok(meta) = std::fs::symlink_metadata(certs_dir)
        && meta.file_type().is_symlink()
    {
        return Err(EmumbleError::validation(format!(
            "certs_dir cannot be a symlink: '{}'",
            certs_dir.display()
        )));
    }

    let mut current = certs_dir.to_path_buf();
    for segment in rel_str.split('/') {
        current.push(segment);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(EmumbleError::validation(format!(
                    "identity path cannot traverse or target a symlink: '{}'",
                    current.display()
                )));
            }
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => break,
            Err(err) => return Err(EmumbleError::storage_io(&current, err)),
        }
    }

    Ok(())
}
