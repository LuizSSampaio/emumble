mod support_core;

use std::fs;

use emumble_core::{ConfigStore, EmumbleError, ServerEndpointKey};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use support_core::{
    IdentityKind, TofuCertInput, TofuOutcome, assert_unix_mode, backdate_tofu_timestamps_on_disk,
    delete_identity, get_identity, list_identities, managed_identity_path, parse_identity_id,
    read_identity_bytes, register_identity_meta, save_identities, save_trusted_certs,
    store_managed_identity, temp_paths, tofu_get, tofu_remove, tofu_replace_trusted,
    tofu_trust_first, tofu_verify, update_identity_label,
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

const SHA256_A: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const SHA256_B: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
const SHA1_A: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn e2e_t1_f13_01_unseen_endpoint_returns_unknown() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open store");
    let ep = ServerEndpointKey::new("unseen.example.org", 64738).expect("endpoint");

    let outcome = tofu_verify(&mut store, &ep, SHA256_A).expect("verify unseen");
    assert_eq!(outcome, TofuOutcome::Unknown);
    assert!(tofu_get(&store, &ep).is_none());
}

#[test]
fn e2e_t1_f13_02_trust_and_lookup_matched_across_reload() {
    let (_dir, paths) = temp_paths();
    let ep = ServerEndpointKey::new("guild.example.org", 64738).expect("endpoint");

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        tofu_trust_first(
            &mut store,
            ep.clone(),
            TofuCertInput {
                sha256_hex: SHA256_A,
                sha1_hex: Some(SHA1_A),
                subject: Some("CN=guild.example.org"),
                issuer: Some("CN=guild.example.org"),
                valid_from: Some("2026-01-01T00:00:00Z"),
                valid_until: Some("2027-01-01T00:00:00Z"),
            },
        )
        .expect("trust first");
        save_trusted_certs(&store).expect("save trusted certs");
    }

    let mut reopened = ConfigStore::open(paths).expect("reopen");
    let outcome = tofu_verify(&mut reopened, &ep, SHA256_A).expect("verify matched");
    assert_eq!(outcome, TofuOutcome::Matched);
}

#[test]
fn e2e_t1_f13_03_lookup_normalizes_host_and_fingerprint() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open");

    let stored_ep = ServerEndpointKey::new("HOST.ORG", 64738).expect("ep");
    tofu_trust_first(
        &mut store,
        stored_ep,
        TofuCertInput {
            sha256_hex: SHA256_A,
            sha1_hex: None,
            subject: None,
            issuer: None,
            valid_from: None,
            valid_until: None,
        },
    )
    .expect("trust");
    save_trusted_certs(&store).expect("save");
    drop(store);

    let mut reopened = ConfigStore::open(paths).expect("reopen");
    let lookup_ep = ServerEndpointKey::new("  host.org ", 64738).expect("trimmed lower ep");
    let colon_upper_fp: String = SHA256_A
        .to_ascii_uppercase()
        .as_bytes()
        .chunks(2)
        .map(|c| std::str::from_utf8(c).expect("ascii hex"))
        .collect::<Vec<_>>()
        .join(":");

    let outcome = tofu_verify(&mut reopened, &lookup_ep, &colon_upper_fp)
        .expect("normalized lookup must succeed");
    assert_eq!(outcome, TofuOutcome::Matched);
}

#[test]
fn e2e_t1_f13_04_distinct_ports_isolated_tofu_records() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open");

    let ep1 = ServerEndpointKey::new("example.org", 64738).expect("ep1");
    let ep2 = ServerEndpointKey::new("example.org", 64739).expect("ep2");

    tofu_trust_first(
        &mut store,
        ep1.clone(),
        TofuCertInput {
            sha256_hex: SHA256_A,
            sha1_hex: None,
            subject: Some("CN=port64738"),
            issuer: None,
            valid_from: None,
            valid_until: None,
        },
    )
    .expect("trust ep1");
    tofu_trust_first(
        &mut store,
        ep2.clone(),
        TofuCertInput {
            sha256_hex: SHA256_B,
            sha1_hex: None,
            subject: Some("CN=port64739"),
            issuer: None,
            valid_from: None,
            valid_until: None,
        },
    )
    .expect("trust ep2");
    save_trusted_certs(&store).expect("save");
    drop(store);

    let mut reopened = ConfigStore::open(paths).expect("reopen");
    assert_eq!(
        tofu_verify(&mut reopened, &ep1, SHA256_A).expect("ep1 match"),
        TofuOutcome::Matched
    );
    assert_eq!(
        tofu_verify(&mut reopened, &ep2, SHA256_B).expect("ep2 match"),
        TofuOutcome::Matched
    );
    assert!(matches!(
        tofu_verify(&mut reopened, &ep1, SHA256_B).expect("ep1 mismatch"),
        TofuOutcome::Mismatch { .. }
    ));
}

#[test]
fn e2e_t1_f13_05_cert_metadata_last_seen_and_remove() {
    let (_dir, paths) = temp_paths();
    let ep = ServerEndpointKey::new("meta.example.org", 64738).expect("ep");

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        tofu_trust_first(
            &mut store,
            ep.clone(),
            TofuCertInput {
                sha256_hex: SHA256_A,
                sha1_hex: Some(SHA1_A),
                subject: Some("CN=meta.example.org"),
                issuer: Some("CN=Custom CA"),
                valid_from: Some("2026-01-01T00:00:00Z"),
                valid_until: Some("2028-01-01T00:00:00Z"),
            },
        )
        .expect("trust");
        save_trusted_certs(&store).expect("save");
    }

    backdate_tofu_timestamps_on_disk(
        &paths.trusted_certs_file(),
        "2020-01-01T00:00:00Z",
        1_577_836_800,
    );

    let mut reopened = ConfigStore::open(paths.clone()).expect("reopen");
    let before = tofu_get(&reopened, &ep)
        .expect("cert metadata present")
        .clone();
    assert_eq!(before.sha1_hex.as_deref(), Some(SHA1_A));
    assert_eq!(before.subject.as_deref(), Some("CN=meta.example.org"));
    assert_eq!(before.issuer.as_deref(), Some("CN=Custom CA"));
    assert_eq!(before.valid_from.as_deref(), Some("2026-01-01T00:00:00Z"));
    assert_eq!(before.valid_until.as_deref(), Some("2028-01-01T00:00:00Z"));

    assert_eq!(
        tofu_verify(&mut reopened, &ep, SHA256_A).expect("verify"),
        TofuOutcome::Matched
    );
    let after = tofu_get(&reopened, &ep).expect("cert metadata still present");
    assert_eq!(
        after.first_seen_unix, before.first_seen_unix,
        "matching TOFU lookup must preserve first_seen_unix"
    );
    assert_ne!(
        after.last_seen_unix, before.last_seen_unix,
        "matching TOFU lookup must update last_seen_unix"
    );

    tofu_remove(&mut reopened, &ep).expect("remove trusted cert");
    save_trusted_certs(&reopened).expect("save after removal");
    drop(reopened);

    let mut after_remove = ConfigStore::open(paths).expect("reopen after remove");
    assert_eq!(
        tofu_verify(&mut after_remove, &ep, SHA256_A).expect("verify removed"),
        TofuOutcome::Unknown
    );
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

#[test]
fn e2e_t2_f13_01_mismatch_never_auto_overwrites() {
    let (_dir, paths) = temp_paths();
    let ep = ServerEndpointKey::new("pin.example.org", 64738).expect("ep");

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        tofu_trust_first(
            &mut store,
            ep.clone(),
            TofuCertInput {
                sha256_hex: SHA256_A,
                sha1_hex: Some(SHA1_A),
                subject: Some("CN=legit"),
                issuer: None,
                valid_from: None,
                valid_until: None,
            },
        )
        .expect("trust legit");
        save_trusted_certs(&store).expect("save");
    }

    let disk_before = fs::read(paths.trusted_certs_file()).expect("read disk before");

    let mut reopened = ConfigStore::open(paths.clone()).expect("reopen");
    let outcome = tofu_verify(&mut reopened, &ep, SHA256_B).expect("verify mismatch");
    assert_eq!(
        outcome,
        TofuOutcome::Mismatch {
            expected_sha256: SHA256_A.to_owned()
        }
    );

    // Explicitly check both in-memory store and disk remain untouched on mismatch
    assert_eq!(
        tofu_get(&reopened, &ep).expect("stored cert").sha256_hex,
        SHA256_A
    );
    save_trusted_certs(&reopened).expect("save");
    let disk_after = fs::read(paths.trusted_certs_file()).expect("read disk after");
    assert_eq!(disk_before, disk_after);

    let reloaded = ConfigStore::open(paths).expect("reload");
    assert_eq!(
        tofu_get(&reloaded, &ep).expect("still cert A").sha256_hex,
        SHA256_A
    );
}

#[test]
fn e2e_t2_f13_02_explicit_retrust_overwrites_mismatch() {
    let (_dir, paths) = temp_paths();
    let ep = ServerEndpointKey::new("rotate.example.org", 64738).expect("ep");

    let mut store = ConfigStore::open(paths.clone()).expect("open");
    tofu_trust_first(
        &mut store,
        ep.clone(),
        TofuCertInput {
            sha256_hex: SHA256_A,
            sha1_hex: None,
            subject: Some("CN=old"),
            issuer: None,
            valid_from: None,
            valid_until: None,
        },
    )
    .expect("trust A");

    tofu_replace_trusted(
        &mut store,
        ep.clone(),
        TofuCertInput {
            sha256_hex: SHA256_B,
            sha1_hex: None,
            subject: Some("CN=rotated"),
            issuer: None,
            valid_from: None,
            valid_until: None,
        },
    )
    .expect("explicitly re-trust B");
    save_trusted_certs(&store).expect("save");
    drop(store);

    let mut reopened = ConfigStore::open(paths).expect("reopen");
    assert_eq!(
        tofu_verify(&mut reopened, &ep, SHA256_B).expect("verify B"),
        TofuOutcome::Matched
    );
    assert!(matches!(
        tofu_verify(&mut reopened, &ep, SHA256_A).expect("A now mismatches"),
        TofuOutcome::Mismatch { .. }
    ));
}

#[test]
fn e2e_t2_f13_03_invalid_sha256_rejected() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open");
    let ep = ServerEndpointKey::new("badfp.example.org", 64738).expect("ep");

    for bad_fp in ["", "abcd", &"zz".repeat(32), &"aa".repeat(31)] {
        let res = tofu_trust_first(
            &mut store,
            ep.clone(),
            TofuCertInput {
                sha256_hex: bad_fp,
                sha1_hex: None,
                subject: None,
                issuer: None,
                valid_from: None,
                valid_until: None,
            },
        );
        assert!(
            matches!(res, Err(EmumbleError::Validation(_))),
            "invalid SHA-256 {bad_fp:?} must fail validation, got {res:?}"
        );
    }
}

#[test]
fn e2e_t2_f13_04_invalid_tofu_endpoint_rejected() {
    assert!(matches!(
        ServerEndpointKey::new("", 64738),
        Err(EmumbleError::Validation(_))
    ));
    assert!(matches!(
        ServerEndpointKey::new("valid.example.org", 0),
        Err(EmumbleError::Validation(_))
    ));
}

#[test]
fn e2e_t2_f13_05_optional_tofu_metadata_none_round_trip() {
    let (_dir, paths) = temp_paths();
    let ep = ServerEndpointKey::new("minimal.example.org", 64738).expect("ep");

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        tofu_trust_first(
            &mut store,
            ep.clone(),
            TofuCertInput {
                sha256_hex: SHA256_A,
                sha1_hex: None,
                subject: None,
                issuer: None,
                valid_from: None,
                valid_until: None,
            },
        )
        .expect("trust minimal");
        save_trusted_certs(&store).expect("save");
    }

    let mut reopened = ConfigStore::open(paths).expect("reopen");
    let cert = tofu_get(&reopened, &ep).expect("present");
    assert_eq!(cert.sha1_hex, None);
    assert_eq!(cert.subject, None);
    assert_eq!(cert.issuer, None);
    assert_eq!(cert.valid_from, None);
    assert_eq!(cert.valid_until, None);
    assert!(!format!("{cert:?}").is_empty());
    assert_eq!(
        tofu_verify(&mut reopened, &ep, SHA256_A).expect("verify"),
        TofuOutcome::Matched
    );
}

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
