use std::os::unix::fs::PermissionsExt;

use super::super::{FileSensitivity, read_optional_bytes, write_atomic};
use super::dir_entry_names;

#[test]
fn write_atomic_secret_unix_permissions_and_ancestor_safety() {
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

    // Overwriting an existing 0o644 file with Secret enforces 0o600 on the new file.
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
