use std::path::PathBuf;

use super::super::{AppPaths, TargetPlatform};
use super::env_from;
use crate::error::EmumbleError;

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
