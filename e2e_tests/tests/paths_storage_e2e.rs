mod support_core;

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use emumble_core::{
    AppPaths, ConfigStore, EmumbleError, FileSensitivity, TargetPlatform, read_optional_bytes,
    read_optional_string, write_atomic,
};
use support_core::{
    assert_unix_mode, list_dir_names, managed_identity_path, normalize_slashes, parse_identity_id,
    temp_paths, write_corrupt_polyglot,
};
use tempfile::TempDir;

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

#[test]
fn e2e_t1_f10_01_write_atomic_standard_round_trip() {
    let dir = TempDir::new().expect("temp dir");
    let target = dir.path().join("nested").join("config").join("sample.dat");
    let payload = b"schema_version = 1\nlabel = \"primary\"\n";

    write_atomic(&target, payload, FileSensitivity::Standard).expect("write_atomic standard");

    let parent = target.parent().expect("parent");
    assert_eq!(
        list_dir_names(parent),
        vec!["sample.dat".to_owned()],
        "write_atomic must leave zero stray temp files"
    );

    let bytes = read_optional_bytes(&target)
        .expect("read_optional_bytes")
        .expect("file exists");
    assert_eq!(bytes, payload);

    let text = read_optional_string(&target)
        .expect("read_optional_string")
        .expect("file exists");
    assert_eq!(text.as_bytes(), payload);
}

#[test]
fn e2e_t1_f10_02_read_optional_nonexistent_none() {
    let dir = TempDir::new().expect("temp dir");
    let missing = dir.path().join("does_not_exist").join("missing.dat");

    assert_eq!(
        read_optional_bytes(&missing).expect("nonexistent bytes -> Ok(None)"),
        None
    );
    assert_eq!(
        read_optional_string(&missing).expect("nonexistent string -> Ok(None)"),
        None
    );
}

#[test]
fn e2e_t1_f10_03_overwrite_shorter_no_trailing_bytes() {
    let dir = TempDir::new().expect("temp dir");
    let target = dir.path().join("store.dat");

    let long_payload = vec![b'A'; 4096];
    write_atomic(&target, &long_payload, FileSensitivity::Standard).expect("write long");
    assert_eq!(fs::read(&target).expect("read long"), long_payload);

    let short_payload = b"short-v2";
    write_atomic(&target, short_payload, FileSensitivity::Standard).expect("overwrite short");
    assert_eq!(fs::read(&target).expect("read short"), short_payload);
}

#[test]
fn e2e_t1_f10_04_secret_permissions_unix() {
    let dir = TempDir::new().expect("temp dir");
    let secret_dir = dir.path().join("private_certs");
    let secret_file = secret_dir.join("client.key.pem");

    write_atomic(
        &secret_file,
        b"-----BEGIN PRIVATE KEY-----\nSECRET\n-----END PRIVATE KEY-----\n",
        FileSensitivity::Secret,
    )
    .expect("write secret");

    assert_unix_mode(&secret_dir, 0o700);
    assert_unix_mode(&secret_file, 0o600);
}

#[test]
fn e2e_t1_f10_05_empty_and_large_payloads() {
    let dir = TempDir::new().expect("temp dir");
    let empty_path = dir.path().join("empty.bin");
    let large_path = dir.path().join("large.bin");

    write_atomic(&empty_path, &[], FileSensitivity::Standard).expect("write empty");
    assert_eq!(
        read_optional_bytes(&empty_path).expect("read empty"),
        Some(Vec::new())
    );

    let large: Vec<u8> = (0..(1_500_000usize))
        .map(|i| ((i * 31 + 7) % 251) as u8)
        .collect();
    write_atomic(&large_path, &large, FileSensitivity::Standard).expect("write 1.5MB");
    assert_eq!(
        read_optional_bytes(&large_path).expect("read 1.5MB"),
        Some(large)
    );
}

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

#[test]
fn e2e_t2_f10_01_secret_overwrite_tightens_0600() {
    let dir = TempDir::new().expect("temp dir");
    let target = dir.path().join("upgraded_secret.dat");

    fs::write(&target, b"public-or-lax-initial-content").expect("seed file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).expect("chmod 0644");
        assert_unix_mode(&target, 0o644);
    }

    write_atomic(&target, b"secret-content", FileSensitivity::Secret)
        .expect("atomic secret overwrite");
    assert_unix_mode(&target, 0o600);
    assert_eq!(fs::read(&target).expect("read"), b"secret-content");
}

#[test]
fn e2e_t2_f10_02_failed_write_preserves_target_and_cleans_tmp() {
    let dir = TempDir::new().expect("temp dir");

    // Case A: targeting an existing directory must fail and leave zero temp files.
    let dir_target = dir.path().join("existing_dir");
    fs::create_dir(&dir_target).expect("create dir");
    let err_a = write_atomic(&dir_target, b"overwrite", FileSensitivity::Standard);
    assert!(
        matches!(err_a, Err(EmumbleError::StorageIo { .. })),
        "writing to a directory must fail with StorageIo, got {err_a:?}"
    );
    assert_eq!(
        list_dir_names(dir.path()),
        vec!["existing_dir".to_owned()],
        "failed write_atomic must leave zero temp files"
    );

    // Case B: parent component is an existing regular file; its contents must stay untouched.
    let blocker_file = dir.path().join("blocker_file");
    let original = b"DO_NOT_CORRUPT_THIS_FILE";
    fs::write(&blocker_file, original).expect("write blocker file");
    let impossible_child = blocker_file.join("child.dat");
    let err_b = write_atomic(&impossible_child, b"new", FileSensitivity::Standard);
    assert!(
        matches!(err_b, Err(EmumbleError::StorageIo { .. })),
        "writing beneath a regular file must fail with StorageIo, got {err_b:?}"
    );
    assert_eq!(fs::read(&blocker_file).expect("read blocker"), original);
}

#[test]
fn e2e_t2_f10_03_non_utf8_read_string_err_bytes_ok() {
    let dir = TempDir::new().expect("temp dir");
    let bin_path = dir.path().join("raw.p12");
    let non_utf8 = [0xFFu8, 0xFE, 0x00, 0x80, 0xC3, 0x28];

    write_atomic(&bin_path, &non_utf8, FileSensitivity::Secret).expect("write binary");

    assert_eq!(
        read_optional_bytes(&bin_path).expect("read_optional_bytes"),
        Some(non_utf8.to_vec())
    );
    assert!(
        read_optional_string(&bin_path).is_err(),
        "read_optional_string must reject non-UTF-8 bytes"
    );
}

#[test]
fn e2e_t2_f10_04_corrupt_store_preserves_or_errors() {
    let (_dir, paths) = temp_paths();
    let cfg_path = paths.config_file();
    write_corrupt_polyglot(&cfg_path);
    let corrupt_bytes = fs::read(&cfg_path).expect("read seeded corrupt bytes");

    let cfg_dir = cfg_path.parent().expect("config parent");
    let res = ConfigStore::open(paths.clone());

    match res {
        Err(EmumbleError::ConfigParse { .. }) => {
            assert_eq!(
                fs::read(&cfg_path).expect("corrupt file remains intact"),
                corrupt_bytes
            );
        }
        Ok(_recovered) => {
            let preserved = list_dir_names(cfg_dir).into_iter().any(|name| {
                let p = cfg_dir.join(&name);
                p.is_file() && fs::read(&p).ok().as_deref() == Some(corrupt_bytes.as_slice())
            });
            assert!(
                preserved,
                "if ConfigStore::open recovers from corrupt config, it must preserve/quarantine the corrupt payload intact on disk"
            );
        }
        Err(other) => panic!("unexpected error variant for corrupt config: {other:?}"),
    }
}

#[test]
fn e2e_t2_f10_05_concurrent_atomic_writers() {
    let dir = TempDir::new().expect("temp dir");
    let target = Arc::new(dir.path().join("concurrent.dat"));

    let threads = 8usize;
    let iters = 25usize;
    let mut valid_payloads = HashSet::new();
    for tid in 0..threads {
        for iter in 0..iters {
            let marker = format!("T{tid:02}-I{iter:02}|");
            valid_payloads.insert(marker.repeat(256).into_bytes());
        }
    }

    let handles: Vec<_> = (0..threads)
        .map(|tid| {
            let target = Arc::clone(&target);
            thread::spawn(move || {
                for iter in 0..iters {
                    let marker = format!("T{tid:02}-I{iter:02}|");
                    let payload = marker.repeat(256).into_bytes();
                    write_atomic(&target, &payload, FileSensitivity::Standard)
                        .expect("concurrent write_atomic must succeed");
                }
            })
        })
        .collect();

    for h in handles {
        h.join().expect("writer thread joined cleanly");
    }

    let final_bytes = fs::read(target.as_ref()).expect("read final file");
    assert!(
        valid_payloads.contains(&final_bytes),
        "final file must match one complete atomic payload without tearing (len={})",
        final_bytes.len()
    );
    assert_eq!(
        list_dir_names(dir.path()),
        vec!["concurrent.dat".to_owned()],
        "concurrent atomic writes must leave zero stray temp files"
    );
}
