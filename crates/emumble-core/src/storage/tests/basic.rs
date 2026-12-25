use std::io;
use std::path::Path;

use super::super::atomic::normalize_parent_dir;
use super::super::{FileSensitivity, read_optional_bytes, read_optional_string, write_atomic};
use super::dir_entry_names;
use crate::error::EmumbleError;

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
