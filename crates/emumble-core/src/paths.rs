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
    let config_base = env_path(&env, "XDG_CONFIG_HOME", TargetPlatform::Linux)
        .or_else(|| {
            home.as_ref()
                .map(|h| join_platform(TargetPlatform::Linux, h, ".config"))
        })
        .ok_or_else(|| {
            EmumbleError::PathResolution(
                "cannot resolve Linux config_dir: neither XDG_CONFIG_HOME nor HOME is a valid absolute path"
                    .to_owned(),
            )
        })?;
    let data_base = env_path(&env, "XDG_DATA_HOME", TargetPlatform::Linux)
        .or_else(|| {
            home.as_ref().map(|h| {
                let local = join_platform(TargetPlatform::Linux, h, ".local");
                join_platform(TargetPlatform::Linux, &local, "share")
            })
        })
        .ok_or_else(|| {
            EmumbleError::PathResolution(
                "cannot resolve Linux data_dir: neither XDG_DATA_HOME nor HOME is a valid absolute path"
                    .to_owned(),
            )
        })?;
    let state_base = env_path(&env, "XDG_STATE_HOME", TargetPlatform::Linux)
        .or_else(|| {
            home.as_ref().map(|h| {
                let local = join_platform(TargetPlatform::Linux, h, ".local");
                join_platform(TargetPlatform::Linux, &local, "state")
            })
        })
        .ok_or_else(|| {
            EmumbleError::PathResolution(
                "cannot resolve Linux logs_dir: neither XDG_STATE_HOME nor HOME is a valid absolute path"
                    .to_owned(),
            )
        })?;

    let config_dir = join_platform(TargetPlatform::Linux, &config_base, APP_DIR_NAME);
    let data_dir = join_platform(TargetPlatform::Linux, &data_base, APP_DIR_NAME);
    let certs_dir = join_platform(TargetPlatform::Linux, &data_dir, "certs");
    let logs_dir = join_platform(
        TargetPlatform::Linux,
        &join_platform(TargetPlatform::Linux, &state_base, APP_DIR_NAME),
        "logs",
    );

    Ok(AppPaths {
        config_dir,
        data_dir,
        certs_dir,
        logs_dir,
    })
}

fn resolve_windows(env: impl Fn(&str) -> Option<OsString>) -> Result<AppPaths> {
    let userprofile = env_path(&env, "USERPROFILE", TargetPlatform::Windows);
    let roaming_base = env_path(&env, "APPDATA", TargetPlatform::Windows)
        .or_else(|| {
            userprofile.as_ref().map(|u| {
                let app_data = join_platform(TargetPlatform::Windows, u, "AppData");
                join_platform(TargetPlatform::Windows, &app_data, "Roaming")
            })
        })
        .ok_or_else(|| {
            EmumbleError::PathResolution(
                "cannot resolve Windows config_dir: neither APPDATA nor USERPROFILE is a valid absolute path"
                    .to_owned(),
            )
        })?;
    let local_base = env_path(&env, "LOCALAPPDATA", TargetPlatform::Windows)
        .or_else(|| {
            userprofile.as_ref().map(|u| {
                let app_data = join_platform(TargetPlatform::Windows, u, "AppData");
                join_platform(TargetPlatform::Windows, &app_data, "Local")
            })
        })
        .ok_or_else(|| {
            EmumbleError::PathResolution(
                "cannot resolve Windows data_dir: neither LOCALAPPDATA nor USERPROFILE is a valid absolute path"
                    .to_owned(),
            )
        })?;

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

    // Drive-letter rooted path, e.g. `C:\...` or `c:/...`.
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }

    // Backslash UNC or Windows device path, e.g. `\\server\share` or `\\?\C:\...`.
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
    match platform {
        TargetPlatform::Linux => {
            let mut joined = base.as_os_str().to_os_string();
            let bytes = base.as_os_str().as_encoded_bytes();
            if !bytes.ends_with(b"/") {
                joined.push("/");
            }
            joined.push(segment);
            PathBuf::from(joined)
        }
        TargetPlatform::Windows => {
            let mut joined = base.as_os_str().to_os_string();
            let bytes = base.as_os_str().as_encoded_bytes();
            if !bytes.ends_with(b"\\") && !bytes.ends_with(b"/") {
                joined.push("\\");
            }
            joined.push(segment);
            PathBuf::from(joined)
        }
    }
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

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Component;

    use super::*;

    fn env_from<'a>(
        pairs: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .into_iter()
            .map(|(k, v)| (k.to_owned(), OsString::from(v)))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn linux_defaults_from_home() {
        let paths =
            AppPaths::resolve_for(TargetPlatform::Linux, env_from([("HOME", "/home/alice")]))
                .expect("resolve Linux defaults");

        assert_eq!(
            paths.config_dir,
            PathBuf::from("/home/alice/.config/emumble")
        );
        assert_eq!(
            paths.data_dir,
            PathBuf::from("/home/alice/.local/share/emumble")
        );
        assert_eq!(
            paths.certs_dir,
            PathBuf::from("/home/alice/.local/share/emumble/certs")
        );
        assert_eq!(
            paths.logs_dir,
            PathBuf::from("/home/alice/.local/state/emumble/logs")
        );

        assert_eq!(
            paths.config_file(),
            PathBuf::from("/home/alice/.config/emumble/config.toml")
        );
        assert_eq!(
            paths.bookmarks_file(),
            PathBuf::from("/home/alice/.config/emumble/bookmarks.toml")
        );
        assert_eq!(
            paths.trusted_certs_file(),
            PathBuf::from("/home/alice/.local/share/emumble/trusted_certs.toml")
        );
        assert_eq!(
            paths.identities_file(),
            PathBuf::from("/home/alice/.local/share/emumble/identities.toml")
        );
        assert_eq!(
            paths.user_overrides_file(),
            PathBuf::from("/home/alice/.local/share/emumble/user_overrides.toml")
        );
    }

    #[test]
    fn linux_xdg_overrides_and_without_home() {
        let paths = AppPaths::resolve_for(
            TargetPlatform::Linux,
            env_from([
                ("XDG_CONFIG_HOME", "/custom/cfg"),
                ("XDG_DATA_HOME", "/custom/data/"),
                ("XDG_STATE_HOME", "/custom/state"),
            ]),
        )
        .expect("resolve Linux from XDG vars without HOME");

        assert_eq!(paths.config_dir, PathBuf::from("/custom/cfg/emumble"));
        assert_eq!(paths.data_dir, PathBuf::from("/custom/data/emumble"));
        assert_eq!(paths.certs_dir, PathBuf::from("/custom/data/emumble/certs"));
        assert_eq!(paths.logs_dir, PathBuf::from("/custom/state/emumble/logs"));

        let trailing_home =
            AppPaths::resolve_for(TargetPlatform::Linux, env_from([("HOME", "/home/alice/")]))
                .expect("resolve Linux trailing slash HOME");
        assert_eq!(
            trailing_home.config_dir,
            PathBuf::from("/home/alice/.config/emumble")
        );
        assert_eq!(
            trailing_home.data_dir,
            PathBuf::from("/home/alice/.local/share/emumble")
        );
        assert_eq!(
            trailing_home.logs_dir,
            PathBuf::from("/home/alice/.local/state/emumble/logs")
        );
        for dir in [
            &trailing_home.config_dir,
            &trailing_home.data_dir,
            &trailing_home.certs_dir,
            &trailing_home.logs_dir,
        ] {
            let rendered = dir.to_string_lossy();
            assert!(!rendered.contains('\\'), "unexpected backslash: {rendered}");
            assert!(!rendered.contains("//"), "double slash: {rendered}");
        }
    }

    #[test]
    fn linux_ignores_empty_whitespace_relative_control_and_windows_xdg() {
        let invalid_xdg = [
            "",
            "   ",
            "rel/dir",
            "./x",
            "../x",
            "~/x",
            r"C:\foo",
            "/bad\0path",
            "/bad\npath",
            " /home/alice",
        ];

        for bad in invalid_xdg {
            let paths = AppPaths::resolve_for(
                TargetPlatform::Linux,
                env_from([
                    ("HOME", "/home/alice"),
                    ("XDG_CONFIG_HOME", bad),
                    ("XDG_DATA_HOME", bad),
                    ("XDG_STATE_HOME", bad),
                ]),
            )
            .expect("invalid XDG values should fall back to HOME");

            assert_eq!(
                paths.config_dir,
                PathBuf::from("/home/alice/.config/emumble"),
                "bad={bad:?}"
            );
            assert_eq!(
                paths.data_dir,
                PathBuf::from("/home/alice/.local/share/emumble"),
                "bad={bad:?}"
            );
            assert_eq!(
                paths.logs_dir,
                PathBuf::from("/home/alice/.local/state/emumble/logs"),
                "bad={bad:?}"
            );
        }

        // Trailing slash produces no double slash.
        let paths = AppPaths::resolve_for(
            TargetPlatform::Linux,
            env_from([("HOME", "/home/alice"), ("XDG_CONFIG_HOME", "/tmp/cfg/")]),
        )
        .expect("trailing slash");
        assert_eq!(paths.config_dir, PathBuf::from("/tmp/cfg/emumble"));
    }

    #[test]
    fn linux_missing_home_and_partial_xdg_returns_error() {
        let err = AppPaths::resolve_for(
            TargetPlatform::Linux,
            env_from([("XDG_CONFIG_HOME", "/tmp/cfg")]),
        )
        .expect_err("missing data/state dirs without HOME must fail");
        assert!(matches!(err, EmumbleError::PathResolution(_)));

        let err = AppPaths::resolve_for(TargetPlatform::Linux, env_from([]))
            .expect_err("empty Linux env must fail");
        assert!(matches!(err, EmumbleError::PathResolution(_)));

        let err =
            AppPaths::resolve_for(TargetPlatform::Linux, env_from([("HOME", "relative/home")]))
                .expect_err("relative HOME must fail");
        assert!(matches!(err, EmumbleError::PathResolution(_)));
    }

    #[cfg(unix)]
    #[test]
    fn linux_non_utf8_absolute_home_is_supported() {
        use std::os::unix::ffi::OsStringExt;

        let raw_home = OsString::from_vec(b"/tmp/user-\xff".to_vec());
        let paths = AppPaths::resolve_for(TargetPlatform::Linux, move |key| {
            (key == "HOME").then(|| raw_home.clone())
        })
        .expect("non-UTF-8 POSIX HOME should be accepted");

        assert!(
            paths
                .config_dir
                .as_os_str()
                .as_encoded_bytes()
                .starts_with(b"/tmp/user-\xff/")
        );
    }

    #[test]
    fn windows_appdata_localappdata_and_pure_separators() {
        let paths = AppPaths::resolve_for(
            TargetPlatform::Windows,
            env_from([
                ("APPDATA", r"C:\Users\alice\AppData\Roaming"),
                ("LOCALAPPDATA", r"C:\Users\alice\AppData\Local"),
            ]),
        )
        .expect("resolve Windows from APPDATA/LOCALAPPDATA without USERPROFILE");

        assert_eq!(
            paths.config_dir,
            PathBuf::from(r"C:\Users\alice\AppData\Roaming\emumble")
        );
        assert_eq!(
            paths.data_dir,
            PathBuf::from(r"C:\Users\alice\AppData\Local\emumble")
        );
        assert_eq!(
            paths.certs_dir,
            PathBuf::from(r"C:\Users\alice\AppData\Local\emumble\certs")
        );
        assert_eq!(
            paths.logs_dir,
            PathBuf::from(r"C:\Users\alice\AppData\Local\emumble\logs")
        );

        for dir in [
            &paths.config_dir,
            &paths.data_dir,
            &paths.certs_dir,
            &paths.logs_dir,
        ] {
            assert!(
                !dir.to_string_lossy().contains('/'),
                "mixed forward slash in simulated Windows path: {}",
                dir.display()
            );
        }
    }

    #[test]
    fn windows_userprofile_fallback_forward_slash_and_unc() {
        let fallback = AppPaths::resolve_for(
            TargetPlatform::Windows,
            env_from([("USERPROFILE", r"C:\Users\bob")]),
        )
        .expect("Windows USERPROFILE fallback");
        assert_eq!(
            fallback.config_dir,
            PathBuf::from(r"C:\Users\bob\AppData\Roaming\emumble")
        );
        assert_eq!(
            fallback.data_dir,
            PathBuf::from(r"C:\Users\bob\AppData\Local\emumble")
        );
        assert_eq!(
            fallback.certs_dir,
            PathBuf::from(r"C:\Users\bob\AppData\Local\emumble\certs")
        );
        assert_eq!(
            fallback.logs_dir,
            PathBuf::from(r"C:\Users\bob\AppData\Local\emumble\logs")
        );

        let slash_and_trailing = AppPaths::resolve_for(
            TargetPlatform::Windows,
            env_from([("APPDATA", "C:/Roam"), ("LOCALAPPDATA", r"D:\Local\")]),
        )
        .expect("forward slash and trailing backslash");
        assert_eq!(
            slash_and_trailing.config_dir,
            PathBuf::from(r"C:/Roam\emumble")
        );
        assert_eq!(
            slash_and_trailing.data_dir,
            PathBuf::from(r"D:\Local\emumble")
        );

        for unc in [
            r"\\server\share",
            r"\\server\share\sub",
            r"\\?\C:\Users\alice",
            r"\\.\pipe\emumble",
        ] {
            let paths = AppPaths::resolve_for(
                TargetPlatform::Windows,
                env_from([("APPDATA", unc), ("LOCALAPPDATA", unc)]),
            )
            .unwrap_or_else(|e| panic!("expected UNC/device path {unc:?} to succeed: {e}"));
            assert_eq!(paths.config_dir, PathBuf::from(format!(r"{unc}\emumble")));
        }
    }

    #[test]
    fn windows_rejects_invalid_paths() {
        let invalid = [
            "",
            "   ",
            r"\\",
            r"\\server",
            r"\\server\",
            r"\\\share",
            r"\\server\   ",
            "C:",
            "C:relative",
            r"1:\dir",
            r"\rooted",
            "/linux/path",
            "//server/share",
            "C:\\bad\0path",
            "C:\\bad\npath",
        ];

        for bad in invalid {
            let err = AppPaths::resolve_for(
                TargetPlatform::Windows,
                env_from([
                    ("APPDATA", bad),
                    ("LOCALAPPDATA", bad),
                    ("USERPROFILE", bad),
                ]),
            )
            .expect_err(&format!("expected invalid Windows path {bad:?} to fail"));
            assert!(matches!(err, EmumbleError::PathResolution(_)));
        }

        let missing_local = AppPaths::resolve_for(
            TargetPlatform::Windows,
            env_from([("APPDATA", r"C:\Users\alice\AppData\Roaming")]),
        )
        .expect_err("missing LOCALAPPDATA and USERPROFILE must fail");
        assert!(matches!(missing_local, EmumbleError::PathResolution(_)));
    }

    #[test]
    fn resolve_uses_host_env_without_disk_io() {
        let paths = AppPaths::resolve();
        #[cfg(not(target_os = "windows"))]
        if std::env::var_os("HOME").is_some() {
            let resolved = paths.expect("resolve should succeed when HOME is set");
            assert!(resolved.config_dir.ends_with("emumble"));
            assert!(resolved.certs_dir.ends_with("certs"));
            assert!(resolved.logs_dir.ends_with("logs"));
        } else {
            let _ = paths;
        }
        #[cfg(target_os = "windows")]
        if std::env::var_os("USERPROFILE").is_some()
            || (std::env::var_os("APPDATA").is_some() && std::env::var_os("LOCALAPPDATA").is_some())
        {
            let resolved = paths.expect("resolve should succeed on Windows");
            assert!(resolved.config_dir.ends_with("emumble"));
        } else {
            let _ = paths;
        }

        // Verify resolve_for never creates directories on disk.
        let tmp = tempfile::tempdir().expect("tempdir");
        let missing_home = tmp.path().join("does-not-exist-home");
        #[cfg(not(target_os = "windows"))]
        let resolved = AppPaths::resolve_for(TargetPlatform::Linux, |k| {
            (k == "HOME").then(|| missing_home.clone().into_os_string())
        })
        .expect("resolve_for with missing dir");
        #[cfg(target_os = "windows")]
        let resolved = AppPaths::resolve_for(TargetPlatform::Windows, |k| {
            matches!(k, "APPDATA" | "LOCALAPPDATA").then(|| missing_home.clone().into_os_string())
        })
        .expect("resolve_for with missing dir");
        assert!(!missing_home.exists());
        assert!(!resolved.config_dir.exists());
        assert!(!resolved.data_dir.exists());
        assert!(!resolved.certs_dir.exists());
        assert!(!resolved.logs_dir.exists());
    }

    #[test]
    fn managed_identity_path_valid_and_invalid_extensions() {
        let paths =
            AppPaths::resolve_for(TargetPlatform::Linux, env_from([("HOME", "/home/alice")]))
                .expect("resolve Linux defaults");
        let id = IdentityId::parse("desktop-main_1").expect("valid identity id");

        for (ext, expected_ext) in [
            ("pem", "pem"),
            (".pem", "pem"),
            ("PEM", "pem"),
            ("p12", "p12"),
            (".p12", "p12"),
            ("pfx", "pfx"),
            ("crt", "crt"),
            ("key", "key"),
            ("der", "der"),
            ("pkcs12", "pkcs12"),
            ("1234567890abcdef", "1234567890abcdef"),
        ] {
            let expected = paths
                .certs_dir
                .join(format!("{}.{expected_ext}", id.as_str()));
            assert_eq!(
                paths
                    .try_managed_identity_path(&id, ext)
                    .expect("valid extension"),
                expected,
                "ext={ext:?}"
            );
            assert_eq!(
                paths.managed_identity_path(&id, ext),
                expected,
                "ext={ext:?}"
            );
        }

        let fallback = paths.certs_dir.join(id.as_str());
        for bad_ext in [
            "",
            ".",
            "..",
            "..pem",
            "pem.bak",
            "pem/../../evil",
            r"pem\..\evil",
            "/etc/passwd",
            "pem ",
            " pem",
            "p em",
            "pem\0",
            "pem\n",
            "café",
            "1234567890abcdefg",
        ] {
            let err = paths
                .try_managed_identity_path(&id, bad_ext)
                .expect_err(&format!("expected invalid ext {bad_ext:?} to fail"));
            assert!(matches!(err, EmumbleError::Validation(_)));

            let safe = paths.managed_identity_path(&id, bad_ext);
            assert_eq!(safe, fallback, "bad_ext={bad_ext:?}");
            assert_eq!(safe.parent(), Some(paths.certs_dir.as_path()));
            assert!(!safe.components().any(|c| matches!(c, Component::ParentDir)));
        }
    }
}
