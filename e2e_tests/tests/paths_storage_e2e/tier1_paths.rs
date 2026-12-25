use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;

use emumble_core::{AppPaths, TargetPlatform};
use tempfile::TempDir;

use crate::support_core::{managed_identity_path, normalize_slashes, parse_identity_id};

#[test]
fn e2e_t1_f09_01_linux_xdg_explicit() {
    let paths = AppPaths::resolve_for(TargetPlatform::Linux, |k| match k {
        "XDG_CONFIG_HOME" => Some(OsString::from("/tmp/xdg_cfg")),
        "XDG_DATA_HOME" => Some(OsString::from("/tmp/xdg_data")),
        "XDG_STATE_HOME" => Some(OsString::from("/tmp/xdg_state")),
        "HOME" => Some(OsString::from("/home/ignored")),
        _ => None,
    })
    .expect("resolve Linux XDG explicit paths");

    assert_eq!(paths.config_dir, PathBuf::from("/tmp/xdg_cfg/emumble"));
    assert_eq!(paths.data_dir, PathBuf::from("/tmp/xdg_data/emumble"));
    assert_eq!(
        paths.certs_dir,
        PathBuf::from("/tmp/xdg_data/emumble/certs")
    );
    assert_eq!(paths.logs_dir, PathBuf::from("/tmp/xdg_state/emumble/logs"));
}

#[test]
fn e2e_t1_f09_02_linux_home_fallback() {
    let paths = AppPaths::resolve_for(TargetPlatform::Linux, |k| match k {
        "HOME" => Some(OsString::from("/home/alice")),
        _ => None,
    })
    .expect("resolve Linux HOME fallback");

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
}

#[test]
fn e2e_t1_f09_03_windows_appdata_explicit() {
    let paths = AppPaths::resolve_for(TargetPlatform::Windows, |k| match k {
        "APPDATA" => Some(OsString::from(r"C:\Users\Alice\AppData\Roaming")),
        "LOCALAPPDATA" => Some(OsString::from(r"C:\Users\Alice\AppData\Local")),
        "USERPROFILE" => Some(OsString::from(r"C:\Users\Ignored")),
        _ => None,
    })
    .expect("resolve Windows APPDATA/LOCALAPPDATA");

    assert_eq!(
        normalize_slashes(&paths.config_dir),
        "C:/Users/Alice/AppData/Roaming/emumble"
    );
    assert_eq!(
        normalize_slashes(&paths.data_dir),
        "C:/Users/Alice/AppData/Local/emumble"
    );
    assert_eq!(
        normalize_slashes(&paths.certs_dir),
        "C:/Users/Alice/AppData/Local/emumble/certs"
    );
    assert_eq!(
        normalize_slashes(&paths.logs_dir),
        "C:/Users/Alice/AppData/Local/emumble/logs"
    );
}

#[test]
fn e2e_t1_f09_04_windows_userprofile_fallback() {
    let paths = AppPaths::resolve_for(TargetPlatform::Windows, |k| match k {
        "USERPROFILE" => Some(OsString::from(r"C:\Users\Bob")),
        _ => None,
    })
    .expect("resolve Windows USERPROFILE fallback");

    assert_eq!(
        normalize_slashes(&paths.config_dir),
        "C:/Users/Bob/AppData/Roaming/emumble"
    );
    assert_eq!(
        normalize_slashes(&paths.data_dir),
        "C:/Users/Bob/AppData/Local/emumble"
    );
    assert_eq!(
        normalize_slashes(&paths.certs_dir),
        "C:/Users/Bob/AppData/Local/emumble/certs"
    );
    assert_eq!(
        normalize_slashes(&paths.logs_dir),
        "C:/Users/Bob/AppData/Local/emumble/logs"
    );
}

#[test]
fn e2e_t1_f09_05_file_path_helpers_no_io() {
    let dir = TempDir::new().expect("temp dir");
    let root = dir.path().join("nonexistent_root");

    let paths = AppPaths::resolve_for(TargetPlatform::Linux, |k| match k {
        "XDG_CONFIG_HOME" => Some(root.join("cfg").into_os_string()),
        "XDG_DATA_HOME" => Some(root.join("data").into_os_string()),
        "XDG_STATE_HOME" => Some(root.join("state").into_os_string()),
        _ => None,
    })
    .expect("resolve_for");

    let id = parse_identity_id("work_cert-1").expect("valid IdentityId");
    let cfg = paths.config_file();
    let bmk = paths.bookmarks_file();
    let tofu = paths.trusted_certs_file();
    let idents = paths.identities_file();
    let ovr = paths.user_overrides_file();
    let managed = managed_identity_path(&paths, &id, "pem").expect("managed path");

    assert_eq!(cfg.parent(), Some(paths.config_dir.as_path()));
    assert_eq!(bmk.parent(), Some(paths.config_dir.as_path()));
    assert_eq!(tofu.parent(), Some(paths.data_dir.as_path()));
    assert_eq!(idents.parent(), Some(paths.data_dir.as_path()));
    assert_eq!(ovr.parent(), Some(paths.data_dir.as_path()));
    assert_eq!(managed.parent(), Some(paths.certs_dir.as_path()));
    assert_eq!(
        managed.file_name().and_then(|s| s.to_str()),
        Some("work_cert-1.pem")
    );

    let all: HashSet<PathBuf> = [cfg, bmk, tofu, idents, ovr, managed].into_iter().collect();
    assert_eq!(all.len(), 6, "all 6 helper paths must be distinct");

    assert!(
        !root.exists(),
        "AppPaths path resolution and helpers must NOT perform disk I/O"
    );
}
