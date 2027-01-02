use std::io;
use std::path::Path;
use std::time::Duration;

use super::{
    ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, FileSensitivity, PERSIST_RETRY_DELAYS_MS,
    is_retryable_windows_persist_error, normalize_parent_dir, read_optional_bytes,
    read_optional_string, retry_persist, write_atomic,
};
use crate::error::EmumbleError;

fn dir_entry_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("read_dir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn read_optional_missing_and_roundtrip_bytes_and_string() {
    let tmp = tempfile::tempdir().expect("tempdir");

    let missing = tmp.path().join("missing.toml");
    assert_eq!(read_optional_bytes(&missing).expect("missing bytes"), None);
    assert_eq!(
        read_optional_string(&missing).expect("missing string"),
        None
    );

    let missing_parent = tmp.path().join("no-such-dir/file.toml");
    assert_eq!(
        read_optional_bytes(&missing_parent).expect("missing parent bytes"),
        None
    );
    assert_eq!(
        read_optional_string(&missing_parent).expect("missing parent string"),
        None
    );

    let empty_file = tmp.path().join("empty.bin");
    write_atomic(&empty_file, &[], FileSensitivity::Standard).expect("write empty");
    assert_eq!(
        read_optional_bytes(&empty_file).expect("read empty bytes"),
        Some(Vec::new())
    );
    assert_eq!(
        read_optional_string(&empty_file).expect("read empty string"),
        Some(String::new())
    );

    let invalid_utf8 = tmp.path().join("binary.bin");
    let raw = [0xff_u8, 0x00, 0xfe, 0x01];
    write_atomic(&invalid_utf8, &raw, FileSensitivity::Standard).expect("write binary");
    assert_eq!(
        read_optional_bytes(&invalid_utf8).expect("read binary bytes"),
        Some(raw.to_vec())
    );
    let utf8_err = read_optional_string(&invalid_utf8).expect_err("invalid UTF-8 must fail");
    match utf8_err {
        EmumbleError::StorageIo { path, source } => {
            assert_eq!(path, invalid_utf8);
            assert_eq!(source.kind(), io::ErrorKind::InvalidData);
        }
        other => panic!("unexpected error variant: {other:?}"),
    }

    let dir_err = read_optional_bytes(tmp.path()).expect_err("directory read must fail");
    assert!(matches!(dir_err, EmumbleError::StorageIo { .. }));

    let empty_path_err = read_optional_bytes(Path::new("")).expect_err("empty path read must fail");
    match empty_path_err {
        EmumbleError::StorageIo { source, .. } => {
            assert_eq!(source.kind(), io::ErrorKind::InvalidInput);
        }
        other => panic!("unexpected error variant: {other:?}"),
    }
}

#[test]
fn write_atomic_overwrite_shrink_and_no_leftover_temps() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let target = tmp.path().join("config.toml");

    let long_payload = "x".repeat(4096);
    write_atomic(&target, long_payload.as_bytes(), FileSensitivity::Standard)
        .expect("write long payload");
    assert_eq!(
        read_optional_string(&target).expect("read long"),
        Some(long_payload)
    );
    assert_eq!(dir_entry_names(tmp.path()), vec!["config.toml"]);

    write_atomic(&target, b"short", FileSensitivity::Standard).expect("overwrite shorter");
    assert_eq!(
        read_optional_bytes(&target).expect("read short"),
        Some(b"short".to_vec())
    );
    assert_eq!(dir_entry_names(tmp.path()), vec!["config.toml"]);

    write_atomic(&target, &[], FileSensitivity::Standard).expect("overwrite empty");
    assert_eq!(
        read_optional_bytes(&target).expect("read empty"),
        Some(Vec::new())
    );
    assert_eq!(dir_entry_names(tmp.path()), vec!["config.toml"]);
}

#[test]
fn write_atomic_normalize_parent_dir() {
    assert_eq!(
        normalize_parent_dir(Path::new("config.toml")),
        Path::new(".")
    );
    assert_eq!(
        normalize_parent_dir(Path::new("/a/b.toml")),
        Path::new("/a")
    );
    assert_eq!(
        normalize_parent_dir(Path::new("dir/b.toml")),
        Path::new("dir")
    );
}

#[test]
fn write_atomic_invalid_targets_and_directory_collision() {
    for bad in ["", "/", ".", ".."] {
        let err = write_atomic(Path::new(bad), b"data", FileSensitivity::Standard)
            .expect_err(&format!("invalid target {bad:?} must fail"));
        match err {
            EmumbleError::StorageIo { source, .. } => {
                assert_eq!(source.kind(), io::ErrorKind::InvalidInput);
            }
            other => panic!("unexpected error variant for {bad:?}: {other:?}"),
        }
    }

    let tmp = tempfile::tempdir().expect("tempdir");
    let existing_dir = tmp.path().join("occupied");
    std::fs::create_dir(&existing_dir).expect("create dir");
    let err = write_atomic(&existing_dir, b"data", FileSensitivity::Standard)
        .expect_err("overwriting directory must fail");
    assert!(matches!(err, EmumbleError::StorageIo { .. }));
    assert!(existing_dir.is_dir());
    assert_eq!(dir_entry_names(tmp.path()), vec!["occupied"]);

    let file_as_parent = tmp.path().join("regular-file");
    write_atomic(&file_as_parent, b"keep", FileSensitivity::Standard).expect("write file");
    let err = write_atomic(
        &file_as_parent.join("child.toml"),
        b"data",
        FileSensitivity::Standard,
    )
    .expect_err("regular file as parent must fail");
    assert!(matches!(err, EmumbleError::StorageIo { .. }));
    assert_eq!(
        read_optional_bytes(&file_as_parent).expect("original intact"),
        Some(b"keep".to_vec())
    );
    assert_eq!(
        dir_entry_names(tmp.path()),
        vec!["occupied", "regular-file"]
    );
}

#[test]
fn retry_persist_state_machine_transient_and_fatal() {
    assert!(is_retryable_windows_persist_error(&io::Error::new(
        io::ErrorKind::PermissionDenied,
        "denied"
    )));
    assert!(is_retryable_windows_persist_error(
        &io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION)
    ));
    assert!(is_retryable_windows_persist_error(
        &io::Error::from_raw_os_error(ERROR_LOCK_VIOLATION)
    ));
    assert!(!is_retryable_windows_persist_error(&io::Error::new(
        io::ErrorKind::InvalidInput,
        "bad input"
    )));

    let mut attempts = 0usize;
    let mut sleeps = Vec::new();
    let ok = retry_persist(
        "temp-handle",
        &PERSIST_RETRY_DELAYS_MS,
        |handle| {
            assert_eq!(handle, "temp-handle");
            attempts += 1;
            match attempts {
                1 => Err((
                    io::Error::new(io::ErrorKind::PermissionDenied, "busy"),
                    handle,
                )),
                2 => Err((
                    io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION),
                    handle,
                )),
                _ => Ok(()),
            }
        },
        is_retryable_windows_persist_error,
        |d| sleeps.push(d),
    );
    assert!(ok.is_ok());
    assert_eq!(attempts, 3);
    assert_eq!(
        sleeps,
        vec![Duration::from_millis(0), Duration::from_millis(1)]
    );

    let mut exhaust_attempts = 0usize;
    let mut exhaust_sleeps = Vec::new();
    let exhausted = retry_persist(
        "temp-exhaust",
        &PERSIST_RETRY_DELAYS_MS,
        |handle| {
            exhaust_attempts += 1;
            Err((io::Error::from_raw_os_error(ERROR_LOCK_VIOLATION), handle))
        },
        is_retryable_windows_persist_error,
        |d| exhaust_sleeps.push(d),
    );
    let (err, returned_handle) = exhausted.expect_err("must exhaust retries");
    assert_eq!(returned_handle, "temp-exhaust");
    assert_eq!(err.raw_os_error(), Some(ERROR_LOCK_VIOLATION));
    assert_eq!(exhaust_attempts, PERSIST_RETRY_DELAYS_MS.len() + 1);
    assert_eq!(
        exhaust_sleeps,
        PERSIST_RETRY_DELAYS_MS
            .iter()
            .map(|&ms| Duration::from_millis(ms))
            .collect::<Vec<_>>()
    );

    let mut fatal_attempts = 0usize;
    let mut fatal_sleeps = 0usize;
    let fatal = retry_persist(
        "temp-fatal",
        &PERSIST_RETRY_DELAYS_MS,
        |handle| {
            fatal_attempts += 1;
            Err((
                io::Error::new(io::ErrorKind::InvalidInput, "invalid"),
                handle,
            ))
        },
        is_retryable_windows_persist_error,
        |_| fatal_sleeps += 1,
    );
    let (fatal_err, fatal_handle) = fatal.expect_err("fatal error must return immediately");
    assert_eq!(fatal_handle, "temp-fatal");
    assert_eq!(fatal_err.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(fatal_attempts, 1);
    assert_eq!(fatal_sleeps, 0);
}

#[cfg(unix)]
#[test]
fn write_atomic_secret_unix_permissions_and_ancestor_safety() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().expect("tempdir");
    let preexisting = tmp.path().join("preexisting");
    std::fs::create_dir(&preexisting).expect("create preexisting");
    std::fs::set_permissions(&preexisting, std::fs::Permissions::from_mode(0o755))
        .expect("chmod 0755");

    let dir_a = preexisting.join("a");
    let dir_b = dir_a.join("b");
    let secret_file = dir_b.join("secret.pem");

    write_atomic(&secret_file, b"PRIVATE-KEY", FileSensitivity::Secret).expect("write secret");

    assert_eq!(
        std::fs::metadata(&preexisting)
            .expect("preexisting meta")
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
    assert_eq!(
        std::fs::metadata(&dir_a)
            .expect("dir_a meta")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        std::fs::metadata(&dir_b)
            .expect("dir_b meta")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        std::fs::metadata(&secret_file)
            .expect("secret meta")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(dir_entry_names(&dir_b), vec!["secret.pem"]);

    let downgrade = tmp.path().join("existing.toml");
    write_atomic(&downgrade, b"public", FileSensitivity::Standard).expect("write std");
    std::fs::set_permissions(&downgrade, std::fs::Permissions::from_mode(0o644))
        .expect("chmod 0644");
    write_atomic(&downgrade, b"secret-now", FileSensitivity::Secret).expect("overwrite secret");
    assert_eq!(
        std::fs::metadata(&downgrade)
            .expect("downgrade meta")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        read_optional_bytes(&downgrade).expect("read secret"),
        Some(b"secret-now".to_vec())
    );
}

#[cfg(unix)]
#[test]
fn write_atomic_replaces_symlink_without_mutating_target() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let sentinel = tmp.path().join("sentinel.txt");
    let link = tmp.path().join("link.toml");

    write_atomic(&sentinel, b"untouched", FileSensitivity::Standard).expect("write sentinel");
    std::os::unix::fs::symlink(&sentinel, &link).expect("create symlink");

    write_atomic(&link, b"replaced", FileSensitivity::Standard).expect("replace symlink");

    let meta = std::fs::symlink_metadata(&link).expect("link meta");
    assert!(!meta.file_type().is_symlink());
    assert!(meta.file_type().is_file());
    assert_eq!(
        read_optional_bytes(&link).expect("read link"),
        Some(b"replaced".to_vec())
    );
    assert_eq!(
        read_optional_bytes(&sentinel).expect("read sentinel"),
        Some(b"untouched".to_vec())
    );
}
