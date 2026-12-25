use std::fs;

use emumble_core::{FileSensitivity, read_optional_bytes, read_optional_string, write_atomic};
use tempfile::TempDir;

use crate::support_core::{assert_unix_mode, list_dir_names};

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
