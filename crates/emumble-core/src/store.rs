use std::io;
use std::path::{Path, PathBuf};

use crate::config::{
    AppConfig, AudioSettings, BookmarksStore, ClientIdentityMeta, IdentitiesStore,
    IdentityImportRequest, ServerBookmark, TofuCertStore, TofuLookup, TrustedServerCert,
    UiSettings, UserLocalOverride, UserOverridesStore, VdoSettings, load_toml_versioned,
    noop_toml_migration, validate_identity_relative_path,
};
use crate::error::{EmumbleError, Result};
use crate::ids::{IdentityId, ServerEndpointKey, ServerId, UserOverrideKey};
use crate::paths::AppPaths;
use crate::storage::{self, FileSensitivity};

/// Unified persistence facade coordinating `config.toml`, `bookmarks.toml`,
/// `trusted_certs.toml`, `identities.toml`, `user_overrides.toml`, and managed
/// certificate files inside `certs_dir`.
///
/// [`ConfigStore::open`] is strictly read-only: missing files initialize to defaults,
/// while corrupt or unsupported-schema files fail without modifying disk contents.
#[derive(Clone, Debug)]
pub struct ConfigStore {
    paths: AppPaths,
    config: AppConfig,
    bookmarks: BookmarksStore,
    trusted_certs: TofuCertStore,
    identities: IdentitiesStore,
    user_overrides: UserOverridesStore,
}

impl ConfigStore {
    /// Opens the configuration store by loading and validating all persisted files read-only.
    pub fn open(paths: AppPaths) -> Result<Self> {
        let config = AppConfig::load_from_path(&paths.config_file())?.value;
        let bookmarks = BookmarksStore::load_from_path(&paths.bookmarks_file())?.value;
        let trusted_certs = TofuCertStore::load_from_path(&paths.trusted_certs_file())?.value;
        let identities = load_toml_versioned::<IdentitiesStore, _>(
            &paths.identities_file(),
            noop_toml_migration,
        )?
        .value;
        let user_overrides =
            UserOverridesStore::load_from_path(&paths.user_overrides_file())?.value;

        Ok(Self {
            paths,
            config,
            bookmarks,
            trusted_certs,
            identities,
            user_overrides,
        })
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    // -----------------------------------------------------------------------
    // Reload & Atomic Save Methods
    // -----------------------------------------------------------------------

    pub fn load_config(&mut self) -> Result<()> {
        self.config = AppConfig::load_from_path(&self.paths.config_file())?.value;
        Ok(())
    }

    pub fn load_bookmarks(&mut self) -> Result<()> {
        self.bookmarks = BookmarksStore::load_from_path(&self.paths.bookmarks_file())?.value;
        Ok(())
    }

    pub fn load_trusted_certs(&mut self) -> Result<()> {
        self.trusted_certs = TofuCertStore::load_from_path(&self.paths.trusted_certs_file())?.value;
        Ok(())
    }

    pub fn load_identities(&mut self) -> Result<()> {
        self.identities = load_toml_versioned::<IdentitiesStore, _>(
            &self.paths.identities_file(),
            noop_toml_migration,
        )?
        .value;
        Ok(())
    }

    pub fn load_user_overrides(&mut self) -> Result<()> {
        self.user_overrides =
            UserOverridesStore::load_from_path(&self.paths.user_overrides_file())?.value;
        Ok(())
    }

    pub fn save_config(&self) -> Result<()> {
        self.config.save_to_path(&self.paths.config_file())
    }

    pub fn save_bookmarks(&self) -> Result<()> {
        self.bookmarks.save_to_path(&self.paths.bookmarks_file())
    }

    pub fn save_trusted_certs(&self) -> Result<()> {
        self.trusted_certs
            .save_to_path(&self.paths.trusted_certs_file())
    }

    pub fn save_identities(&self) -> Result<()> {
        let path = self.paths.identities_file();
        let content = self.identities.to_toml_string(&path)?;
        storage::write_atomic(&path, content.as_bytes(), FileSensitivity::Secret)
    }

    pub fn save_user_overrides(&self) -> Result<()> {
        self.user_overrides
            .save_to_path(&self.paths.user_overrides_file())
    }

    pub fn save_all(&self) -> Result<()> {
        self.save_config()?;
        self.save_bookmarks()?;
        self.save_trusted_certs()?;
        self.save_identities()?;
        self.save_user_overrides()?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Unified AppConfig, Audio, VDO.ninja & UI Settings (F15, F17)
    // -----------------------------------------------------------------------

    pub fn app_config(&self) -> &AppConfig {
        &self.config
    }

    pub fn set_app_config(&mut self, config: AppConfig) -> Result<()> {
        config.validate()?;
        self.config = config;
        Ok(())
    }

    pub fn audio_settings(&self) -> &AudioSettings {
        &self.config.audio
    }

    pub fn set_audio_settings(&mut self, settings: AudioSettings) -> Result<()> {
        settings.validate()?;
        self.config.audio = settings;
        Ok(())
    }

    pub fn vdo_settings(&self) -> &VdoSettings {
        &self.config.vdo
    }

    pub fn set_vdo_settings(&mut self, settings: VdoSettings) -> Result<()> {
        settings.validate()?;
        self.config.vdo = settings;
        Ok(())
    }

    pub fn ui_settings(&self) -> &UiSettings {
        &self.config.ui
    }

    pub fn set_ui_settings(&mut self, settings: UiSettings) -> Result<()> {
        settings.validate()?;
        self.config.ui = settings;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Server Bookmarks (F12)
    // -----------------------------------------------------------------------

    pub fn bookmarks(&self) -> &[ServerBookmark] {
        self.bookmarks.list()
    }

    pub fn bookmarks_store(&self) -> &BookmarksStore {
        &self.bookmarks
    }

    pub fn bookmark(&self, id: &ServerId) -> Option<&ServerBookmark> {
        self.bookmarks.get(id)
    }

    pub fn add_bookmark(&mut self, bookmark: ServerBookmark) -> Result<()> {
        self.bookmarks.add(bookmark)
    }

    pub fn update_bookmark(&mut self, bookmark: ServerBookmark) -> Result<()> {
        self.bookmarks.update(bookmark)
    }

    pub fn remove_bookmark(&mut self, id: &ServerId) -> Result<ServerBookmark> {
        self.bookmarks.remove(id)
    }

    pub fn reorder_bookmarks(&mut self, ordered_ids: &[ServerId]) -> Result<()> {
        self.bookmarks.reorder_by_ids(ordered_ids)
    }

    pub fn move_bookmark(&mut self, from: usize, to: usize) -> Result<()> {
        self.bookmarks.move_index(from, to)
    }

    // -----------------------------------------------------------------------
    // TOFU Trusted Server Certificates (F13)
    // -----------------------------------------------------------------------

    pub fn trusted_certs(&self) -> &TofuCertStore {
        &self.trusted_certs
    }

    pub fn trusted_cert(&self, endpoint: &ServerEndpointKey) -> Option<&TrustedServerCert> {
        self.trusted_certs.get(endpoint)
    }

    /// Pure read-only TOFU fingerprint check.
    pub fn lookup_trusted_cert(
        &self,
        endpoint: &ServerEndpointKey,
        actual_sha256: &str,
    ) -> Result<TofuLookup> {
        self.trusted_certs.lookup(endpoint, actual_sha256)
    }

    /// Verifies a presented certificate SHA-256 fingerprint.
    ///
    /// If the fingerprint matches, advances `last_seen_unix` to the current UTC
    /// Unix timestamp while preserving `first_seen_unix`. Never mutates `Unknown`
    /// or `Mismatch` entries.
    pub fn verify_trusted_cert(
        &mut self,
        endpoint: &ServerEndpointKey,
        actual_sha256: &str,
    ) -> Result<TofuLookup> {
        match self.trusted_certs.lookup(endpoint, actual_sha256)? {
            TofuLookup::Matched(_) => {
                let now = current_unix_timestamp();
                self.trusted_certs.touch_last_seen(endpoint, now)?;
                let updated =
                    self.trusted_certs.get(endpoint).cloned().ok_or_else(|| {
                        EmumbleError::not_found(format!("trusted cert '{endpoint}'"))
                    })?;
                Ok(TofuLookup::Matched(updated))
            }
            other => Ok(other),
        }
    }

    /// Pins a newly trusted server certificate; refuses to overwrite a mismatch.
    pub fn trust_server_cert(
        &mut self,
        endpoint: ServerEndpointKey,
        cert: TrustedServerCert,
    ) -> Result<()> {
        self.trusted_certs.trust_new(endpoint, cert)
    }

    pub fn touch_trusted_cert(
        &mut self,
        endpoint: &ServerEndpointKey,
        seen_at_unix: i64,
    ) -> Result<()> {
        self.trusted_certs.touch_last_seen(endpoint, seen_at_unix)
    }

    pub fn replace_trusted_cert(
        &mut self,
        endpoint: ServerEndpointKey,
        cert: TrustedServerCert,
    ) -> Result<Option<TrustedServerCert>> {
        self.trusted_certs.replace_trusted(endpoint, cert)
    }

    pub fn remove_trusted_cert(
        &mut self,
        endpoint: &ServerEndpointKey,
    ) -> Option<TrustedServerCert> {
        self.trusted_certs.remove(endpoint)
    }

    // -----------------------------------------------------------------------
    // Managed Client Identities (F14)
    // -----------------------------------------------------------------------

    pub fn identities(&self) -> &[ClientIdentityMeta] {
        self.identities.list()
    }

    pub fn identities_store(&self) -> &IdentitiesStore {
        &self.identities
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
        let meta = req.to_metadata()?;
        let mut preview = self.identities.clone();
        preview.add(meta.clone())?;

        let dest = preview.resolve_path(&self.paths.certs_dir, &meta.id)?;
        ensure_no_symlinks_under(&self.paths.certs_dir, &meta.relative_path, &dest)?;

        storage::write_atomic(&dest, req.material.as_bytes(), FileSensitivity::Secret)?;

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
        let meta = self
            .identities
            .get(id)
            .ok_or_else(|| EmumbleError::not_found(format!("identity '{id}'")))?
            .clone();
        let dest = self.identities.resolve_path(&self.paths.certs_dir, id)?;
        ensure_no_symlinks_under(&self.paths.certs_dir, &meta.relative_path, &dest)?;

        let idx = self
            .identities
            .identities
            .iter()
            .position(|m| &m.id == id)
            .ok_or_else(|| EmumbleError::not_found(format!("identity '{id}'")))?;
        let removed = self.identities.identities.remove(idx);

        if let Err(err) = self.save_identities() {
            self.identities.identities.insert(idx, removed);
            return Err(err);
        }

        match std::fs::remove_file(&dest) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(EmumbleError::storage_io(&dest, err)),
        }

        Ok(removed)
    }

    // -----------------------------------------------------------------------
    // Per-User Local Overrides (F16)
    // -----------------------------------------------------------------------

    pub fn user_overrides(&self) -> &UserOverridesStore {
        &self.user_overrides
    }

    pub fn user_override(&self, key: &UserOverrideKey) -> Option<&UserLocalOverride> {
        self.user_overrides.get(key)
    }

    pub fn effective_user_override(&self, key: &UserOverrideKey) -> (f32, bool) {
        self.user_overrides.effective(key)
    }

    pub fn set_user_override(
        &mut self,
        key: UserOverrideKey,
        entry: UserLocalOverride,
    ) -> Result<()> {
        self.user_overrides.set(key, entry)
    }

    pub fn set_user_override_values(
        &mut self,
        key: UserOverrideKey,
        volume: f32,
        muted: bool,
    ) -> Result<()> {
        self.user_overrides.set_values(key, volume, muted)
    }

    pub fn reset_user_override(&mut self, key: &UserOverrideKey) -> Option<UserLocalOverride> {
        self.user_overrides.reset(key)
    }

    pub fn remove_user_override(&mut self, key: &UserOverrideKey) -> Option<UserLocalOverride> {
        self.user_overrides.remove(key)
    }
}

fn current_unix_timestamp() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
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
