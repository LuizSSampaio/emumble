use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Component, PathBuf};

use super::{AppPaths, TargetPlatform};
use crate::error::EmumbleError;
use crate::ids::IdentityId;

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
    let paths = AppPaths::resolve_for(TargetPlatform::Linux, env_from([("HOME", "/home/alice")]))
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

#[test]
fn linux_defaults_from_home() {
    let paths = AppPaths::resolve_for(TargetPlatform::Linux, env_from([("HOME", "/home/alice")]))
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

    let err = AppPaths::resolve_for(TargetPlatform::Linux, env_from([("HOME", "relative/home")]))
        .expect_err("relative HOME must fail");
    assert!(matches!(err, EmumbleError::PathResolution(_)));
}

#[cfg(unix)]
#[test]
fn linux_non_utf8_absolute_home_is_supported() {
    use std::ffi::OsString;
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
