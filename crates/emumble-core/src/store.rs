mod bookmarks;
mod color_schemes;
mod identities;
mod overrides;
mod settings;
mod tofu;

use crate::config::{
    AppConfig, BookmarksStore, ColorSchemeLibrary, IdentitiesStore, TofuCertStore,
    UserOverridesStore, load_toml_versioned, noop_toml_migration,
};
use crate::error::Result;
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
    color_schemes: ColorSchemeLibrary,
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
        let color_schemes = ColorSchemeLibrary::load_from_dir(&paths.color_schemes_dir())?;

        Ok(Self {
            paths,
            config,
            bookmarks,
            trusted_certs,
            identities,
            user_overrides,
            color_schemes,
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
}
