use std::path::PathBuf;

use super::super::{AppPaths, TargetPlatform};
use super::env_from;
use crate::error::EmumbleError;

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
