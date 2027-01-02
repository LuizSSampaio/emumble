//! Cross-platform application directory resolution without disk I/O or global env mutation.

#[cfg(test)]
mod tests;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::error::{EmumbleError, Result};
use crate::ids::IdentityId;

const APP_DIR_NAME: &str = "emumble";
const MAX_IDENTITY_EXT_LEN: usize = 16;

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

    /// Synthetic non-persisting placeholder paths used by [`crate::ConfigStore::in_memory`].
    pub(crate) fn in_memory_placeholder() -> Self {
        let base = PathBuf::from("/emumble-in-memory");
        Self {
            config_dir: base.join("config"),
            data_dir: base.join("data"),
            certs_dir: base.join("certs"),
            logs_dir: base.join("logs"),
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

fn resolve_linux(env: impl Fn(&str) -> Option<OsString>) -> Result<AppPaths> {
    let home = env_path(&env, "HOME", TargetPlatform::Linux);
    let resolve_xdg = |var: &str, fallback_segments: &[&str], dir_label: &str| {
        env_path(&env, var, TargetPlatform::Linux)
            .or_else(|| {
                home.as_ref()
                    .map(|h| join_segments(TargetPlatform::Linux, h, fallback_segments))
            })
            .ok_or_else(|| {
                EmumbleError::PathResolution(format!(
                    "cannot resolve Linux {dir_label}: neither {var} nor HOME is a valid absolute path"
                ))
            })
    };

    let config_base = resolve_xdg("XDG_CONFIG_HOME", &[".config"], "config_dir")?;
    let data_base = resolve_xdg("XDG_DATA_HOME", &[".local", "share"], "data_dir")?;
    let state_base = resolve_xdg("XDG_STATE_HOME", &[".local", "state"], "logs_dir")?;

    let config_dir = join_platform(TargetPlatform::Linux, &config_base, APP_DIR_NAME);
    let data_dir = join_platform(TargetPlatform::Linux, &data_base, APP_DIR_NAME);
    let certs_dir = join_platform(TargetPlatform::Linux, &data_dir, "certs");
    let logs_dir = join_segments(TargetPlatform::Linux, &state_base, &[APP_DIR_NAME, "logs"]);

    Ok(AppPaths {
        config_dir,
        data_dir,
        certs_dir,
        logs_dir,
    })
}

fn resolve_windows(env: impl Fn(&str) -> Option<OsString>) -> Result<AppPaths> {
    let userprofile = env_path(&env, "USERPROFILE", TargetPlatform::Windows);
    let resolve_win = |var: &str, fallback_sub: &str, dir_label: &str| {
        env_path(&env, var, TargetPlatform::Windows)
            .or_else(|| {
                userprofile.as_ref().map(|u| {
                    join_segments(TargetPlatform::Windows, u, &["AppData", fallback_sub])
                })
            })
            .ok_or_else(|| {
                EmumbleError::PathResolution(format!(
                    "cannot resolve Windows {dir_label}: neither {var} nor USERPROFILE is a valid absolute path"
                ))
            })
    };

    let roaming_base = resolve_win("APPDATA", "Roaming", "config_dir")?;
    let local_base = resolve_win("LOCALAPPDATA", "Local", "data_dir")?;

    let config_dir = join_platform(TargetPlatform::Windows, &roaming_base, APP_DIR_NAME);
    let data_dir = join_platform(TargetPlatform::Windows, &local_base, APP_DIR_NAME);
    let certs_dir = join_platform(TargetPlatform::Windows, &data_dir, "certs");
    let logs_dir = join_platform(TargetPlatform::Windows, &data_dir, "logs");

    Ok(AppPaths {
        config_dir,
        data_dir,
        certs_dir,
        logs_dir,
    })
}

fn is_non_empty_clean_env_path(raw: &OsStr) -> bool {
    if raw.is_empty() {
        return false;
    }
    let bytes = raw.as_encoded_bytes();
    if bytes.contains(&0) {
        return false;
    }
    if let Some(s) = raw.to_str() {
        !s.trim().is_empty() && !s.chars().any(char::is_control)
    } else {
        !bytes.iter().all(u8::is_ascii_whitespace) && !bytes.iter().any(|&b| b < 0x20 || b == 0x7f)
    }
}

fn is_non_blank_component(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => !s.trim().is_empty(),
        Err(_) => !bytes.iter().all(u8::is_ascii_whitespace),
    }
}

fn is_linux_absolute(raw: &OsStr) -> bool {
    is_non_empty_clean_env_path(raw) && raw.as_encoded_bytes().starts_with(b"/")
}

fn is_windows_absolute(raw: &OsStr) -> bool {
    if !is_non_empty_clean_env_path(raw) {
        return false;
    }
    let bytes = raw.as_encoded_bytes();

    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }

    if let Some(rest) = bytes.strip_prefix(b"\\\\")
        && let Some(sep_idx) = rest.iter().position(|&b| b == b'\\' || b == b'/')
    {
        let server = &rest[..sep_idx];
        let after_server = &rest[sep_idx + 1..];
        let share_end = after_server
            .iter()
            .position(|&b| b == b'\\' || b == b'/')
            .unwrap_or(after_server.len());
        let share = &after_server[..share_end];
        return is_non_blank_component(server) && is_non_blank_component(share);
    }

    false
}

fn env_path(
    env: &impl Fn(&str) -> Option<OsString>,
    key: &str,
    platform: TargetPlatform,
) -> Option<PathBuf> {
    let val = env(key)?;
    let valid = match platform {
        TargetPlatform::Linux => is_linux_absolute(&val),
        TargetPlatform::Windows => is_windows_absolute(&val),
    };
    valid.then(|| PathBuf::from(val))
}

fn join_platform(platform: TargetPlatform, base: &Path, segment: &str) -> PathBuf {
    let mut joined = base.as_os_str().to_os_string();
    let bytes = base.as_os_str().as_encoded_bytes();
    match platform {
        TargetPlatform::Linux => {
            if !bytes.ends_with(b"/") {
                joined.push("/");
            }
        }
        TargetPlatform::Windows => {
            if !bytes.ends_with(b"\\") && !bytes.ends_with(b"/") {
                joined.push("\\");
            }
        }
    }
    joined.push(segment);
    PathBuf::from(joined)
}

fn join_segments(platform: TargetPlatform, base: &Path, segments: &[&str]) -> PathBuf {
    segments.iter().fold(base.to_path_buf(), |acc, seg| {
        join_platform(platform, &acc, seg)
    })
}

fn normalize_identity_ext(ext: &str) -> Result<String> {
    let normalized = ext.strip_prefix('.').unwrap_or(ext);
    if normalized.is_empty() {
        return Err(EmumbleError::validation(format!(
            "identity file extension cannot be empty: {ext:?}"
        )));
    }
    if normalized.len() > MAX_IDENTITY_EXT_LEN
        || !normalized.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(EmumbleError::validation(format!(
            "identity file extension must be 1..={MAX_IDENTITY_EXT_LEN} ASCII alphanumeric characters (with optional single leading '.'): {ext:?}"
        )));
    }
    Ok(normalized.to_ascii_lowercase())
}
