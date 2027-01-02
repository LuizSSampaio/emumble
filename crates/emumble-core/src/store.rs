mod identities;

use crate::config::{
    AppConfig, AudioSettings, BookmarksStore, ColorScheme, ColorSchemeLibrary, IdentitiesStore,
    ServerBookmark, SoundSettings, TofuCertStore, TofuLookup, TrustedServerCert, UiSettings,
    UserLocalOverride, UserOverridesStore, VdoSettings, color_scheme_file_path,
    is_builtin_color_scheme,
};
use crate::error::{EmumbleError, Result};
use crate::ids::{ServerEndpointKey, ServerId, UserOverrideKey};
use crate::paths::AppPaths;

/// Unified persistence facade coordinating `config.toml`, `bookmarks.toml`,
/// `trusted_certs.toml`, `identities.toml`, `user_overrides.toml`, managed
/// certificate files inside `certs_dir`, and custom color schemes under `themes/`.
///
/// [`ConfigStore::open`] is strictly read-only: missing files initialize to defaults,
/// while corrupt or unsupported-schema files fail without modifying disk contents.
/// [`ConfigStore::in_memory`] constructs a non-persisting store backed by defaults
/// so callers never need a parallel fallback state.
#[derive(Clone, Debug)]
pub struct ConfigStore {
    paths: AppPaths,
    persist_to_disk: bool,
    config: AppConfig,
    bookmarks: BookmarksStore,
    trusted_certs: TofuCertStore,
    identities: IdentitiesStore,
    user_overrides: UserOverridesStore,
    color_schemes: ColorSchemeLibrary,
}

impl ConfigStore {
    /// Opens the configuration store by loading and validating all persisted files read-only.
    pub fn open(paths: AppPaths) -> Result<Self> {
        let config = AppConfig::load_from_path(&paths.config_file())?.value;
        let bookmarks = BookmarksStore::load_from_path(&paths.bookmarks_file())?.value;
        let trusted_certs = TofuCertStore::load_from_path(&paths.trusted_certs_file())?.value;
        let identities = IdentitiesStore::load_from_path(&paths.identities_file())?.value;
        let user_overrides =
            UserOverridesStore::load_from_path(&paths.user_overrides_file())?.value;
        let color_schemes = ColorSchemeLibrary::load_from_dir(&paths.color_schemes_dir())?;

        Ok(Self {
            paths,
            persist_to_disk: true,
            config,
            bookmarks,
            trusted_certs,
            identities,
            user_overrides,
            color_schemes,
        })
    }

    /// Creates an in-memory configuration store initialized with defaults and no disk I/O.
    pub fn in_memory() -> Self {
        Self {
            paths: AppPaths::in_memory_placeholder(),
            persist_to_disk: false,
            config: AppConfig::default(),
            bookmarks: BookmarksStore::default(),
            trusted_certs: TofuCertStore::default(),
            identities: IdentitiesStore::default(),
            user_overrides: UserOverridesStore::default(),
            color_schemes: ColorSchemeLibrary::default(),
        }
    }

    /// Returns whether this store persists mutations to disk.
    pub fn is_persistent(&self) -> bool {
        self.persist_to_disk
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    // -----------------------------------------------------------------------
    // Atomic Save Methods
    // -----------------------------------------------------------------------

    pub fn save_config(&self) -> Result<()> {
        if !self.persist_to_disk {
            return self.config.validate();
        }
        self.config.save_to_path(&self.paths.config_file())
    }

    pub fn save_bookmarks(&self) -> Result<()> {
        if !self.persist_to_disk {
            return self.bookmarks.validate();
        }
        self.bookmarks.save_to_path(&self.paths.bookmarks_file())
    }

    pub fn save_trusted_certs(&self) -> Result<()> {
        if !self.persist_to_disk {
            return self.trusted_certs.validate();
        }
        self.trusted_certs
            .save_to_path(&self.paths.trusted_certs_file())
    }

    pub fn save_identities(&self) -> Result<()> {
        if !self.persist_to_disk {
            return self.identities.validate();
        }
        self.identities.save_to_path(&self.paths.identities_file())
    }

    pub fn save_user_overrides(&self) -> Result<()> {
        if !self.persist_to_disk {
            return self.user_overrides.validate();
        }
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
    // Server Bookmarks (F12)
    // -----------------------------------------------------------------------

    pub fn bookmarks(&self) -> &[ServerBookmark] {
        self.bookmarks.list()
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
                let now = crate::current_unix_timestamp();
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
    // Unified AppConfig, Audio, VDO.ninja, UI & Sound Settings (F15, F17)
    // -----------------------------------------------------------------------

    pub fn app_config(&self) -> &AppConfig {
        &self.config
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

    pub fn sound_settings(&self) -> &SoundSettings {
        &self.config.sounds
    }

    pub fn set_sound_settings(&mut self, settings: SoundSettings) -> Result<()> {
        settings.validate()?;
        self.config.sounds = settings;
        Ok(())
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

    // -----------------------------------------------------------------------
    // Color Schemes
    // -----------------------------------------------------------------------

    /// Returns all loaded color schemes sorted by display name.
    pub fn color_schemes(&self) -> &[ColorScheme] {
        self.color_schemes.schemes()
    }

    pub fn color_scheme(&self, id: &str) -> Option<&ColorScheme> {
        self.color_schemes.get(id)
    }

    /// Validates, writes `<schemes_dir>/<id>.json` when persistent, and updates the catalog.
    pub fn save_color_scheme(&mut self, scheme: ColorScheme) -> Result<()> {
        scheme.validate()?;
        if self.persist_to_disk {
            let _ = scheme.save_to_dir(&self.paths.color_schemes_dir())?;
        }
        self.color_schemes.upsert(scheme)
    }

    /// Deletes a custom color scheme (refusing bundled IDs), returning `true` if present.
    pub fn delete_color_scheme(&mut self, id: &str) -> Result<bool> {
        if is_builtin_color_scheme(id) {
            return Err(EmumbleError::validation(format!(
                "cannot delete built-in color scheme '{id}'"
            )));
        }
        let path = color_scheme_file_path(&self.paths.color_schemes_dir(), id)?;
        let existed = self.color_schemes.get(id).is_some();
        if self.persist_to_disk {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(EmumbleError::storage_io(path, err)),
            }
        }
        self.color_schemes.remove(id);
        Ok(existed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{
        ACCENT_COUNT, CURRENT_COLOR_SCHEME_SCHEMA_VERSION, ThemeColors, ThemeVariant,
    };

    fn sample_scheme(id: &str, name: &str) -> ColorScheme {
        let mut colors = ThemeColors::default();
        for &(key, _) in ThemeColors::FIELDS {
            *colors.get_mut(key).expect("field") = "#112233".to_owned();
        }
        let variant = ThemeVariant {
            colors,
            accents: vec!["#ff0000".to_owned(); ACCENT_COUNT],
        };
        ColorScheme {
            schema_version: CURRENT_COLOR_SCHEME_SCHEMA_VERSION,
            id: id.to_owned(),
            name: name.to_owned(),
            dark: variant.clone(),
            light: variant,
        }
    }

    #[test]
    fn in_memory_store_handles_crud_without_disk_io_and_rejects_identity_files() {
        let mut store = ConfigStore::in_memory();
        assert!(!store.is_persistent());

        let bm = ServerBookmark::new("Main", "voice.example.org", "alice").expect("bookmark");
        let bm_id = bm.id.clone();
        store.add_bookmark(bm).expect("add");
        assert_eq!(store.bookmarks().len(), 1);
        store.save_bookmarks().expect("in-memory save bookmarks");
        store.remove_bookmark(&bm_id).expect("remove");
        assert!(store.bookmarks().is_empty());

        let mut audio = store.audio_settings().clone();
        audio.opus_bitrate_bps = 64_000;
        store.set_audio_settings(audio).expect("set audio");
        store.save_all().expect("in-memory save_all");

        let scheme = sample_scheme("custom-one", "Custom One");
        store
            .save_color_scheme(scheme.clone())
            .expect("upsert scheme");
        assert_eq!(store.color_scheme("custom-one"), Some(&scheme));
        assert!(store.delete_color_scheme("nord").is_err());
        assert!(
            store
                .delete_color_scheme("custom-one")
                .expect("delete custom")
        );
        assert!(store.color_schemes().is_empty());

        let ep = ServerEndpointKey::new("example.org", 64738).expect("ep");
        let cert = TrustedServerCert::new(
            "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            None,
            None,
            None,
            None,
            None,
            1_700_000_000,
        )
        .expect("cert");
        store.trust_server_cert(ep.clone(), cert).expect("trust");
        assert!(store.trusted_cert(&ep).is_some());

        let ov = UserOverrideKey::new(
            ServerId::parse("srv-1").expect("srv"),
            crate::UserKey::name("Bob").expect("user"),
        );
        store
            .set_user_override_values(ov.clone(), 1.5, true)
            .expect("set override");
        assert_eq!(store.effective_user_override(&ov), (1.5, true));

        let req = crate::config::IdentityImportRequest {
            id: crate::IdentityId::parse("id-1").expect("id"),
            label: "Test".to_owned(),
            common_name: None,
            format: crate::config::IdentityFormat::Pem,
            material: crate::config::IdentityMaterial::new(b"pem".to_vec(), None).expect("mat"),
            created_at_unix: 1,
        };
        assert!(store.import_identity(req).is_err());
        assert!(
            store
                .read_identity_bytes(&crate::IdentityId::parse("id-1").unwrap())
                .is_err()
        );
        assert!(
            store
                .remove_identity(&crate::IdentityId::parse("id-1").unwrap())
                .is_err()
        );
        assert!(!store.paths().config_dir.exists());
    }
}
