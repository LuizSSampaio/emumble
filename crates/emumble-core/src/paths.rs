mod linux;
mod validation;
mod windows;

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::path::PathBuf;

use crate::error::Result;
use crate::ids::IdentityId;
use linux::resolve_linux;
use validation::normalize_identity_ext;
use windows::resolve_windows;

const APP_DIR_NAME: &str = "emumble";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TargetPlatform {
    Linux,
    Windows,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub certs_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl AppPaths {
    /// Resolves application directories from the current host environment without
    /// creating any directories on disk.
    pub fn resolve() -> Result<Self> {
        #[cfg(target_os = "windows")]
        let platform = TargetPlatform::Windows;
        #[cfg(not(target_os = "windows"))]
        let platform = TargetPlatform::Linux;

        Self::resolve_for(platform, |key| std::env::var_os(key))
    }

    /// Resolves application directories for `platform` using an injectable
    /// environment lookup closure, without reading host globals or performing I/O.
    pub fn resolve_for(
        platform: TargetPlatform,
        env: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self> {
        match platform {
            TargetPlatform::Linux => resolve_linux(env),
            TargetPlatform::Windows => resolve_windows(env),
        }
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub fn bookmarks_file(&self) -> PathBuf {
        self.config_dir.join("bookmarks.toml")
    }

    pub fn trusted_certs_file(&self) -> PathBuf {
        self.data_dir.join("trusted_certs.toml")
    }

    pub fn identities_file(&self) -> PathBuf {
        self.data_dir.join("identities.toml")
    }

    pub fn user_overrides_file(&self) -> PathBuf {
        self.data_dir.join("user_overrides.toml")
    }

    /// Directory holding user-created color scheme JSON files (`<config_dir>/themes`).
    pub fn color_schemes_dir(&self) -> PathBuf {
        self.config_dir.join("themes")
    }

    /// Builds a validated managed identity file path inside [`Self::certs_dir`].
    ///
    /// Prefer this method over [`Self::managed_identity_path`] for persistence paths
    /// so invalid extensions fail explicitly with [`EmumbleError::Validation`].
    pub fn try_managed_identity_path(&self, id: &IdentityId, ext: &str) -> Result<PathBuf> {
        let clean_ext = normalize_identity_ext(ext)?;
        Ok(self
            .certs_dir
            .join(format!("{}.{}", id.as_str(), clean_ext)))
    }

    /// Builds a managed identity file path inside [`Self::certs_dir`].
    ///
    /// If `ext` is invalid (empty, too long, non-ASCII-alphanumeric, or contains
    /// path separators or extra dots), this falls back to `<certs_dir>/<id>` so the
    /// returned path can never panic or escape [`Self::certs_dir`].
    /// New persistence callers should use [`Self::try_managed_identity_path`].
    pub fn managed_identity_path(&self, id: &IdentityId, ext: &str) -> PathBuf {
        match normalize_identity_ext(ext) {
            Ok(clean_ext) => self
                .certs_dir
                .join(format!("{}.{}", id.as_str(), clean_ext)),
            Err(_) => self.certs_dir.join(id.as_str()),
        }
    }
}
