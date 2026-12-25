use std::collections::HashSet;
use std::fs;
use std::sync::Arc;
use std::thread;

use emumble_core::{
    ConfigStore, EmumbleError, FileSensitivity, read_optional_bytes, read_optional_string,
    write_atomic,
};
use tempfile::TempDir;

use crate::support_core::{assert_unix_mode, list_dir_names, temp_paths, write_corrupt_polyglot};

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
