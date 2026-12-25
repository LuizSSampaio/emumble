use std::fs;

use emumble_core::{ConfigStore, EmumbleError};

use crate::support_core::{
    IdentityKind, delete_identity, managed_identity_path, parse_identity_id, read_identity_bytes,
    register_identity_meta, save_identities, store_managed_identity, temp_paths,
    update_identity_label,
};
use crate::{SHA1_A, SHA256_A};

#[test]
fn e2e_t2_f14_01_invalid_identity_id_leaves_certs_dir_clean() {
    let (_dir, paths) = temp_paths();
    for bad in ["../etc", "a/b", "", "my.cert", "has space"] {
        assert!(
            matches!(parse_identity_id(bad), Err(EmumbleError::Validation(_))),
            "expected invalid IdentityId for {bad:?}"
        );
    }
    assert!(
        !paths.certs_dir.exists() || fs::read_dir(&paths.certs_dir).unwrap().next().is_none(),
        "invalid identity IDs must leave certs_dir empty/untouched"
    );
}

#[test]
fn e2e_t2_f14_02_duplicate_identity_id_preserves_existing() {
    let (_dir, paths) = temp_paths();
    let id = parse_identity_id("dup-cert").expect("id");
    let mut store = ConfigStore::open(paths).expect("open");

    let original_bytes = b"ORIGINAL_PEM_KEY_BYTES";
    store_managed_identity(
        &mut store,
        id.clone(),
        "Original",
        IdentityKind::Pem,
        original_bytes,
        None,
    )
    .expect("first store");

    let dup = store_managed_identity(
        &mut store,
        id.clone(),
        "Overwrite Attempt",
        IdentityKind::Pem,
        b"MALICIOUS_REPLACEMENT",
        None,
    );
    assert!(
        matches!(dup, Err(EmumbleError::Validation(_))),
        "duplicate IdentityId must fail cleanly, got {dup:?}"
    );
    assert_eq!(
        read_identity_bytes(&store, &id).expect("existing bytes intact"),
        original_bytes
    );
}

#[test]
fn e2e_t2_f14_03_missing_identity_id_returns_not_found() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open");
    let missing = parse_identity_id("does-not-exist").expect("id");

    assert!(matches!(
        read_identity_bytes(&store, &missing),
        Err(EmumbleError::NotFound(_))
    ));
    assert!(matches!(
        delete_identity(&mut store, &missing),
        Err(EmumbleError::NotFound(_))
    ));
    assert!(matches!(
        update_identity_label(&mut store, &missing, "New"),
        Err(EmumbleError::NotFound(_))
    ));
}

#[test]
fn e2e_t2_f14_04_invalid_sha1_sha256_metadata_rejected() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open");

    let bad_sha1_id = parse_identity_id("bad-sha1").expect("id1");
    let res1 = register_identity_meta(
        &mut store,
        bad_sha1_id,
        "Bad SHA1",
        IdentityKind::Pem,
        "not-40-hex",
        SHA256_A,
    );
    assert!(
        matches!(res1, Err(EmumbleError::Validation(_))),
        "invalid SHA-1 must fail validation, got {res1:?}"
    );

    let bad_sha256_id = parse_identity_id("bad-sha256").expect("id2");
    let res2 = register_identity_meta(
        &mut store,
        bad_sha256_id,
        "Bad SHA256",
        IdentityKind::Pem,
        SHA1_A,
        "1234",
    );
    assert!(
        matches!(res2, Err(EmumbleError::Validation(_))),
        "invalid SHA-256 must fail validation, got {res2:?}"
    );
}

#[test]
fn e2e_t2_f14_05_deleted_managed_file_errors_cleanly() {
    let (_dir, paths) = temp_paths();
    let id = parse_identity_id("externally-deleted").expect("id");

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        store_managed_identity(
            &mut store,
            id.clone(),
            "External Delete Target",
            IdentityKind::Pem,
            b"PEM-TO-BE-DELETED",
            None,
        )
        .expect("store");
        save_identities(&store).expect("save");
    }

    let managed_path = managed_identity_path(&paths, &id, "pem").expect("managed path");
    fs::remove_file(&managed_path).expect("externally delete managed pem");

    let reopened = ConfigStore::open(paths).expect("reopen metadata store");
    let res = read_identity_bytes(&reopened, &id);
    assert!(
        matches!(
            res,
            Err(EmumbleError::StorageIo { .. } | EmumbleError::NotFound(_))
        ),
        "missing managed file on disk must return StorageIo or NotFound without panic, got {res:?}"
    );
}
