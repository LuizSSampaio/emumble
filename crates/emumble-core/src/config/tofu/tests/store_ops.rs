use std::path::Path;

use super::super::{TofuCertStore, TofuLookup, TrustedServerCert};
use super::{SHA1_A, SHA256_A, SHA256_B, colon_format};
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::error::EmumbleError;
use crate::ids::ServerEndpointKey;

#[test]
fn lookup_trust_new_touch_replace_remove_and_summary() {
    let mut store = TofuCertStore::new();
    let ep = ServerEndpointKey::new("Voice.Example.COM", 64738).expect("ep");
    let raw_unnormalized_ep = ServerEndpointKey {
        host: "  VOICE.example.com ".to_owned(),
        port: 64738,
    };

    // Malformed actual_sha256 rejected even when endpoint is unknown.
    assert!(matches!(
        store.lookup(&ep, "not-a-hash"),
        Err(EmumbleError::Validation(_))
    ));
    assert_eq!(
        store.lookup(&ep, SHA256_A).expect("unknown"),
        TofuLookup::Unknown
    );

    let cert_a = TrustedServerCert::new(
        &colon_format(SHA256_A),
        Some(SHA1_A),
        Some("CN=voice".to_owned()),
        Some("CN=issuer".to_owned()),
        Some("2026-01-01".to_owned()),
        Some("2027-01-01".to_owned()),
        1000,
    )
    .expect("cert a");
    let summary = cert_a.to_summary();
    assert_eq!(
        TrustedServerCert::from_summary(&summary, 1000).expect("from_summary"),
        cert_a
    );

    store
        .trust_new(raw_unnormalized_ep.clone(), cert_a.clone())
        .expect("trust_new");
    assert_eq!(store.len(), 1);
    assert_eq!(
        store.lookup(&ep, &colon_format(SHA256_A)).expect("match"),
        TofuLookup::Matched(cert_a.clone())
    );

    // Idempotent trust_new on matching hash preserves first_seen and takes max last_seen.
    let mut cert_a_later = cert_a.clone();
    cert_a_later.first_seen_unix = 9999;
    cert_a_later.last_seen_unix = 2500;
    store
        .trust_new(ep.clone(), cert_a_later)
        .expect("idempotent trust");
    let after_idem = store.get(&ep).expect("present");
    assert_eq!(after_idem.first_seen_unix, 1000);
    assert_eq!(after_idem.last_seen_unix, 2500);

    // Mismatch lookup and trust_new never overwrite pinned cert.
    let before = store.clone();
    let mismatch = store.lookup(&ep, SHA256_B).expect("mismatch lookup");
    assert!(matches!(
        mismatch,
        TofuLookup::Mismatch { ref actual_sha256, .. } if actual_sha256 == SHA256_B
    ));
    assert_eq!(store, before);

    let cert_b =
        TrustedServerCert::new(SHA256_B, None, None, None, None, None, 3000).expect("cert b");
    assert!(matches!(
        store.trust_new(ep.clone(), cert_b.clone()),
        Err(EmumbleError::Validation(_))
    ));
    assert_eq!(store, before);

    // touch_last_seen preserves first_seen_unix and errors NotFound for unknown endpoint.
    store
        .touch_last_seen(&raw_unnormalized_ep, 4000)
        .expect("touch");
    assert_eq!(store.get(&ep).expect("present").first_seen_unix, 1000);
    assert_eq!(store.get(&ep).expect("present").last_seen_unix, 4000);
    let unknown_ep = ServerEndpointKey::new("unknown.test", 64738).expect("unknown");
    assert!(matches!(
        store.touch_last_seen(&unknown_ep, 4000),
        Err(EmumbleError::NotFound(_))
    ));

    // replace_trusted explicitly updates and returns old record.
    let old = store
        .replace_trusted(ep.clone(), cert_b.clone())
        .expect("replace")
        .expect("had previous");
    assert_eq!(old.sha256_hex, SHA256_A);
    assert_eq!(store.get(&ep), Some(&cert_b));
    assert_eq!(store.iter().count(), 1);

    // remove returns entry.
    assert_eq!(store.remove(&ep), Some(cert_b));
    assert!(store.is_empty());

    // Invalid struct-literal endpoint handled safely.
    let invalid_ep = ServerEndpointKey {
        host: "bad host".to_owned(),
        port: 0,
    };
    assert_eq!(store.get(&invalid_ep), None);
    assert_eq!(store.remove(&invalid_ep), None);
    assert!(store.lookup(&invalid_ep, SHA256_A).is_err());
}

#[test]
fn schema_migration_future_version_unknown_fields_and_persistence() {
    let v0 = format!(
        "[entries.\"example.com:64738\"]\nsha256_hex = \"{}\"\nfuture_field = 123\n",
        colon_format(SHA256_A)
    );
    let loaded = TofuCertStore::from_toml_str(&v0, Path::new("trusted_certs.toml"))
        .expect("v0 tofu migrates");
    assert!(loaded.migrated);
    assert_eq!(loaded.source_version, 0);
    assert_eq!(loaded.value.schema_version(), CURRENT_SCHEMA_VERSION);
    let ep = ServerEndpointKey::new("example.com", 64738).expect("ep");
    assert_eq!(loaded.value.get(&ep).expect("entry").sha256_hex, SHA256_A);

    let err = TofuCertStore::from_toml_str("schema_version = 2\n", Path::new("trusted_certs.toml"))
        .expect_err("future version must fail");
    assert!(matches!(
        err,
        EmumbleError::UnsupportedSchemaVersion {
            found: 2,
            max_supported: CURRENT_SCHEMA_VERSION
        }
    ));

    let tmp = tempfile::tempdir().expect("tempdir");
    let path = tmp.path().join("trusted_certs.toml");
    loaded.value.save_to_path(&path).expect("save tofu");
    let reloaded = TofuCertStore::load_from_path(&path).expect("reload tofu");
    assert!(reloaded.existed);
    assert!(!reloaded.migrated);
    assert_eq!(reloaded.value, loaded.value);
}
