use std::fs;

use emumble_core::ConfigStore;
use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::support_core::{
    IdentityKind, assert_unix_mode, delete_identity, get_identity, list_identities,
    managed_identity_path, parse_identity_id, read_identity_bytes, save_identities,
    store_managed_identity, temp_paths, update_identity_label,
};

fn expected_fingerprints(bytes: &[u8]) -> (String, String) {
    let sha1_hex: String = Sha1::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let sha256_hex: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    (sha1_hex, sha256_hex)
}

#[test]
fn e2e_t1_f14_01_managed_pem_identity_persists() {
    let (_dir, paths) = temp_paths();
    let id = parse_identity_id("desktop-main").expect("id");
    let pem_bytes = b"-----BEGIN CERTIFICATE-----\nMIIB...\n-----END CERTIFICATE-----\n";
    let (expected_sha1, expected_sha256) = expected_fingerprints(pem_bytes);

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let meta = store_managed_identity(
            &mut store,
            id.clone(),
            "Desktop Main",
            IdentityKind::Pem,
            pem_bytes,
            None,
        )
        .expect("store managed pem");
        assert_eq!(meta.id, id);
        assert_eq!(meta.label, "Desktop Main");
        save_identities(&store).expect("save identities");
    }

    let expected_path = managed_identity_path(&paths, &id, "pem").expect("managed path");
    assert!(
        expected_path.starts_with(&paths.certs_dir),
        "managed PEM must live inside certs_dir"
    );
    assert_eq!(fs::read(&expected_path).expect("read pem"), pem_bytes);

    let reopened = ConfigStore::open(paths).expect("reopen");
    let loaded = get_identity(&reopened, &id).expect("identity metadata");
    assert_eq!(loaded.label, "Desktop Main");
    assert_eq!(loaded.sha1_hex, expected_sha1);
    assert_eq!(loaded.sha256_hex, expected_sha256);
    assert_eq!(
        read_identity_bytes(&reopened, &id).expect("read identity bytes"),
        pem_bytes
    );
}

#[test]
fn e2e_t1_f14_02_managed_p12_binary_verbatim_round_trip() {
    let (_dir, paths) = temp_paths();
    let id = parse_identity_id("hardware-p12").expect("id");
    let p12_bytes: Vec<u8> = [0x30, 0x82, 0x04, 0xFF, 0xFE, 0x00, 0x80, 0xAB, 0xCD, 0xEF]
        .into_iter()
        .cycle()
        .take(512)
        .collect();

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        store_managed_identity(
            &mut store,
            id.clone(),
            "PKCS#12 Export",
            IdentityKind::P12,
            &p12_bytes,
            Some("p12-passphrase"),
        )
        .expect("store p12");
        save_identities(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    let loaded_bytes = read_identity_bytes(&reopened, &id).expect("read binary p12");
    assert_eq!(loaded_bytes, p12_bytes);
}

#[test]
fn e2e_t1_f14_03_managed_identity_unix_0600_perms() {
    let (_dir, paths) = temp_paths();
    let id = parse_identity_id("unix-perm-cert").expect("id");
    let mut store = ConfigStore::open(paths.clone()).expect("open");

    store_managed_identity(
        &mut store,
        id.clone(),
        "Unix Perm Check",
        IdentityKind::Pem,
        b"PRIVATE CERT MATERIAL",
        None,
    )
    .expect("store managed identity");
    save_identities(&store).expect("save identities");

    let cert_file = managed_identity_path(&paths, &id, "pem").expect("managed path");
    assert_unix_mode(&paths.certs_dir, 0o700);
    assert_unix_mode(&cert_file, 0o600);
    assert_unix_mode(&paths.identities_file(), 0o600);
}

#[test]
fn e2e_t1_f14_04_identity_list_update_delete_persists() {
    let (_dir, paths) = temp_paths();
    let id1 = parse_identity_id("ident-one").expect("id1");
    let id2 = parse_identity_id("ident-two").expect("id2");

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        store_managed_identity(
            &mut store,
            id1.clone(),
            "Original One",
            IdentityKind::Pem,
            b"PEM-1",
            None,
        )
        .expect("add 1");
        store_managed_identity(
            &mut store,
            id2.clone(),
            "Original Two",
            IdentityKind::Pem,
            b"PEM-2",
            None,
        )
        .expect("add 2");

        update_identity_label(&mut store, &id1, "Renamed One").expect("rename");
        delete_identity(&mut store, &id2).expect("delete id2");
        save_identities(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    let all = list_identities(&reopened);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, id1);
    assert_eq!(all[0].label, "Renamed One");
    assert!(get_identity(&reopened, &id2).is_none());
}

#[test]
fn e2e_t1_f14_05_identity_debug_redacts_secrets() {
    let (_dir, paths) = temp_paths();
    let id = parse_identity_id("secret-ident").expect("id");
    let mut store = ConfigStore::open(paths).expect("open");

    let secret_key_marker = "PRIVATE_KEY_SECRET_MATERIAL_XYZ_987";
    let secret_pass = "IdentityPassphrase!2026";
    let pem =
        format!("-----BEGIN PRIVATE KEY-----\n{secret_key_marker}\n-----END PRIVATE KEY-----\n");

    let meta = store_managed_identity(
        &mut store,
        id,
        "Redaction Check",
        IdentityKind::Pem,
        pem.as_bytes(),
        Some(secret_pass),
    )
    .expect("store identity");

    let meta_dbg = format!("{meta:?}");
    assert!(!meta_dbg.contains(secret_key_marker));
    assert!(!meta_dbg.contains(secret_pass));

    let store_dbg = format!("{store:?}");
    assert!(!store_dbg.contains(secret_key_marker));
    assert!(!store_dbg.contains(secret_pass));
}
