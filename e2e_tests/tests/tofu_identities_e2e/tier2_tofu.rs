use std::fs;

use emumble_core::{ConfigStore, EmumbleError, ServerEndpointKey};

use crate::support_core::{
    TofuCertInput, TofuOutcome, save_trusted_certs, temp_paths, tofu_get, tofu_replace_trusted,
    tofu_trust_first, tofu_verify,
};
use crate::{SHA1_A, SHA256_A, SHA256_B};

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
