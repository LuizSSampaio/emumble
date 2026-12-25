use emumble_core::{ConfigStore, ServerEndpointKey};

use crate::support_core::{
    TofuCertInput, TofuOutcome, backdate_tofu_timestamps_on_disk, save_trusted_certs, temp_paths,
    tofu_get, tofu_remove, tofu_trust_first, tofu_verify,
};
use crate::{SHA1_A, SHA256_A, SHA256_B};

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
