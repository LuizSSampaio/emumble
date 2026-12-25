use std::ffi::OsString;
use std::path::PathBuf;

use emumble_core::{AppPaths, EmumbleError, TargetPlatform};

use crate::support_core::{managed_identity_path, parse_identity_id, temp_paths};

#[test]
fn e2e_t2_f09_01_xdg_relative_and_empty_ignored() {
    let paths = AppPaths::resolve_for(TargetPlatform::Linux, |k| match k {
        "XDG_CONFIG_HOME" => Some(OsString::from("relative/cfg")),
        "XDG_DATA_HOME" => Some(OsString::from("")),
        "XDG_STATE_HOME" => Some(OsString::from("./relative_state")),
        "HOME" => Some(OsString::from("/home/xdg_user")),
        _ => None,
    })
    .expect("relative/empty XDG vars must fall back to HOME");

    assert_eq!(
        paths.config_dir,
        PathBuf::from("/home/xdg_user/.config/emumble")
    );
    assert_eq!(
        paths.data_dir,
        PathBuf::from("/home/xdg_user/.local/share/emumble")
    );
    assert_eq!(
        paths.certs_dir,
        PathBuf::from("/home/xdg_user/.local/share/emumble/certs")
    );
    assert_eq!(
        paths.logs_dir,
        PathBuf::from("/home/xdg_user/.local/state/emumble/logs")
    );
}

#[test]
fn e2e_t2_f09_02_linux_missing_home_error() {
    let empty_res = AppPaths::resolve_for(TargetPlatform::Linux, |_| None);
    assert!(
        matches!(empty_res, Err(EmumbleError::PathResolution(_))),
        "expected PathResolution on empty Linux env, got {empty_res:?}"
    );

    let empty_home = AppPaths::resolve_for(TargetPlatform::Linux, |k| match k {
        "HOME" => Some(OsString::from("")),
        _ => None,
    });
    assert!(
        matches!(empty_home, Err(EmumbleError::PathResolution(_))),
        "expected PathResolution on empty HOME, got {empty_home:?}"
    );

    let rel_home = AppPaths::resolve_for(TargetPlatform::Linux, |k| match k {
        "HOME" => Some(OsString::from("relative/home")),
        _ => None,
    });
    assert!(
        matches!(rel_home, Err(EmumbleError::PathResolution(_))),
        "expected PathResolution on relative HOME, got {rel_home:?}"
    );
}

#[test]
fn e2e_t2_f09_03_windows_missing_vars_error() {
    let none_set = AppPaths::resolve_for(TargetPlatform::Windows, |_| None);
    assert!(matches!(none_set, Err(EmumbleError::PathResolution(_))));

    let only_appdata = AppPaths::resolve_for(TargetPlatform::Windows, |k| match k {
        "APPDATA" => Some(OsString::from(r"C:\Users\Alice\AppData\Roaming")),
        _ => None,
    });
    assert!(
        matches!(only_appdata, Err(EmumbleError::PathResolution(_))),
        "missing LOCALAPPDATA + USERPROFILE must fail: {only_appdata:?}"
    );

    let only_localappdata = AppPaths::resolve_for(TargetPlatform::Windows, |k| match k {
        "LOCALAPPDATA" => Some(OsString::from(r"C:\Users\Alice\AppData\Local")),
        _ => None,
    });
    assert!(
        matches!(only_localappdata, Err(EmumbleError::PathResolution(_))),
        "missing APPDATA + USERPROFILE must fail: {only_localappdata:?}"
    );

    let all_empty = AppPaths::resolve_for(TargetPlatform::Windows, |k| match k {
        "APPDATA" | "LOCALAPPDATA" | "USERPROFILE" => Some(OsString::from("")),
        _ => None,
    });
    assert!(matches!(all_empty, Err(EmumbleError::PathResolution(_))));
}

#[test]
fn e2e_t2_f09_04_managed_identity_path_ext_sanitized() {
    let (_dir, paths) = temp_paths();
    let id = parse_identity_id("cert-alpha").expect("valid id");

    let dot_pem = managed_identity_path(&paths, &id, ".pem").expect("dot-prefixed ext");
    let plain_pem = managed_identity_path(&paths, &id, "pem").expect("plain ext");
    assert_eq!(dot_pem, plain_pem);
    assert_eq!(dot_pem.parent(), Some(paths.certs_dir.as_path()));

    for unsafe_ext in ["../evil", "..\\evil", "pem/sub", "pem\\sub", "a\0b"] {
        match managed_identity_path(&paths, &id, unsafe_ext) {
            Ok(resolved) => {
                assert_eq!(
                    resolved.parent(),
                    Some(paths.certs_dir.as_path()),
                    "sanitized path for {unsafe_ext:?} must remain directly inside certs_dir: {resolved:?}"
                );
                assert!(
                    !resolved
                        .components()
                        .any(|c| matches!(c, std::path::Component::ParentDir)),
                    "path must never contain '..': {resolved:?}"
                );
            }
            Err(EmumbleError::Validation(_)) => {}
            Err(other) => panic!("unexpected error for ext {unsafe_ext:?}: {other:?}"),
        }
    }
}

#[test]
fn e2e_t2_f09_05_resolve_current_host_matches_resolve_for() {
    let resolved = AppPaths::resolve().expect("AppPaths::resolve on current host");
    let host_platform = if cfg!(windows) {
        TargetPlatform::Windows
    } else {
        TargetPlatform::Linux
    };
    let expected = AppPaths::resolve_for(host_platform, |k| std::env::var_os(k))
        .expect("resolve_for with host env lookup");
    assert_eq!(resolved, expected);
}
