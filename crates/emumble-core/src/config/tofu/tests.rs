use std::path::Path;

use super::{
    TofuCertStore, TofuLookup, TrustedServerCert, normalize_sha1_hex, normalize_sha256_hex,
};
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::error::EmumbleError;
use crate::ids::ServerEndpointKey;

const SHA256_A: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const SHA256_B: &str = "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";
const SHA1_A: &str = "0123456789abcdef0123456789abcdef01234567";

fn colon_format(hex: &str) -> String {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| {
            std::str::from_utf8(pair)
                .expect("ascii hex")
                .to_ascii_uppercase()
        })
        .collect::<Vec<_>>()
        .join(":")
}

#[test]
fn json_versioned_deserialization_rejects_null_and_normalizes_v0() {
    assert!(serde_json::from_str::<TofuCertStore>(r#"{"schema_version":null}"#).is_err());
    assert!(serde_json::from_str::<TofuCertStore>(r#"{"schema_version":2}"#).is_err());

    let v0 = serde_json::from_str::<TofuCertStore>(r#"{"schema_version":0}"#)
        .expect("explicit v0 JSON should migrate");
    assert_eq!(v0.schema_version(), CURRENT_SCHEMA_VERSION);
}

#[test]
fn fingerprint_normalization_accepts_valid_and_rejects_malformed() {
    let colon_256 = colon_format(SHA256_A);
    let upper_256 = SHA256_A.to_ascii_uppercase();
    let spaced_256 = colon_256.replace(':', ": ");
    let wrapped_256 = format!("  {} {} \n", &SHA256_A[..32], &SHA256_A[32..]);

    assert_eq!(normalize_sha256_hex(SHA256_A).expect("lower"), SHA256_A);
    assert_eq!(normalize_sha256_hex(&upper_256).expect("upper"), SHA256_A);
    assert_eq!(normalize_sha256_hex(&colon_256).expect("colon"), SHA256_A);
    assert_eq!(normalize_sha256_hex(&spaced_256).expect("spaced"), SHA256_A);
    assert_eq!(
        normalize_sha256_hex(&wrapped_256).expect("wrapped"),
        SHA256_A
    );

    let colon_1 = colon_format(SHA1_A);
    assert_eq!(normalize_sha1_hex(SHA1_A).expect("sha1 lower"), SHA1_A);
    assert_eq!(normalize_sha1_hex(&colon_1).expect("sha1 colon"), SHA1_A);

    let bad_256_cases = [
        "".to_owned(),
        "   ".to_owned(),
        ":".to_owned(),
        format!(":{}", colon_256),
        format!("{}:", colon_256),
        format!("{}::{}", &colon_256[..2], &colon_256[3..]),
        format!("{}: :{}", &colon_256[..2], &colon_256[3..]),
        format!("a:b:{}", &colon_256[4..]),
        colon_256.replace(':', "-"),
        colon_256.replace(':', "."),
        format!("0x{SHA256_A}"),
        format!("{}\u{00A0}{}", &SHA256_A[..32], &SHA256_A[32..]),
        format!("\u{00A0}{SHA256_A}"),
        format!("{SHA256_A}\u{00A0}"),
        format!("\u{2003}{SHA256_A}"),
        format!("{SHA256_A}\u{3000}"),
        SHA256_A[..63].to_owned(),
        SHA256_A[..62].to_owned(),
        format!("{SHA256_A}aa"),
        format!("zz{}", &SHA256_A[2..]),
    ];

    for bad in bad_256_cases {
        assert!(
            normalize_sha256_hex(&bad).is_err(),
            "expected SHA-256 rejection for {bad:?}"
        );
    }

    assert!(normalize_sha1_hex("").is_err());
    assert!(normalize_sha1_hex(&SHA1_A[..39]).is_err());
    assert!(normalize_sha1_hex(&format!("{SHA1_A}00")).is_err());
    assert!(normalize_sha1_hex(&format!("0x{SHA1_A}")).is_err());
    assert!(normalize_sha1_hex(&colon_1.replace(':', "-")).is_err());
    assert!(normalize_sha1_hex(&format!("\u{00A0}{SHA1_A}")).is_err());
    assert!(normalize_sha1_hex(&format!("{SHA1_A}\u{00A0}")).is_err());
}

#[test]
fn toml_roundtrip_ordering_and_duplicate_endpoint_rejection() {
    let mut store = TofuCertStore::new();
    assert!(store.is_empty());

    let ep_domain = ServerEndpointKey::new("Mumble.Example.COM", 64738).expect("domain");
    let ep_v4 = ServerEndpointKey::new("127.0.0.1", 64738).expect("v4");
    let ep_lo6 = ServerEndpointKey::new("::1", 64738).expect("lo6");
    let ep_v6 = ServerEndpointKey::new("2001:0DB8:0:0::1", 64738).expect("v6");

    let cert_full = TrustedServerCert::new(
        &colon_format(SHA256_A),
        Some(&colon_format(SHA1_A)),
        Some("CN=mumble.example.com".to_owned()),
        Some("CN=Root CA".to_owned()),
        Some("2026-01-01T00:00:00Z".to_owned()),
        Some("2027-01-01T00:00:00Z".to_owned()),
        1_700_000_000,
    )
    .expect("cert full");
    let cert_min = TrustedServerCert::new(SHA256_B, None, None, None, None, None, 1_700_000_001)
        .expect("cert min");

    store.trust_new(ep_domain, cert_full).expect("trust domain");
    store.trust_new(ep_v4, cert_min.clone()).expect("trust v4");
    store
        .trust_new(ep_lo6, cert_min.clone())
        .expect("trust lo6");
    store.trust_new(ep_v6, cert_min).expect("trust v6");

    let toml_text = store
        .to_toml_string(Path::new("trusted_certs.toml"))
        .expect("serialize");
    let ver_idx = toml_text
        .find("schema_version = 1")
        .expect("schema_version");
    let entry_idx = toml_text.find("[entries.").expect("entries section");
    assert!(ver_idx < entry_idx, "toml_text=\n{toml_text}");
    assert!(toml_text.contains("\"[::1]:64738\""));
    assert!(toml_text.contains("\"[2001:db8::1]:64738\""));
    assert!(toml_text.contains("\"mumble.example.com:64738\""));

    let decoded = TofuCertStore::from_toml_str(&toml_text, Path::new("trusted_certs.toml"))
        .expect("roundtrip");
    assert!(!decoded.migrated);
    assert_eq!(decoded.value, store);

    let empty = TofuCertStore::new();
    let empty_toml = empty
        .to_toml_string(Path::new("trusted_certs.toml"))
        .expect("empty toml");
    let empty_decoded = TofuCertStore::from_toml_str(&empty_toml, Path::new("trusted_certs.toml"))
        .expect("empty roundtrip");
    assert!(empty_decoded.value.is_empty());

    let dup_toml_cases = [
        format!(
            "schema_version = 1\n[entries.\"Example.COM:64738\"]\nsha256_hex = \"{SHA256_A}\"\n[entries.\"example.com:64738\"]\nsha256_hex = \"{SHA256_B}\"\n"
        ),
        format!(
            "schema_version = 1\n[entries.\"[2001:0DB8::1]:64738\"]\nsha256_hex = \"{SHA256_A}\"\n[entries.\"[2001:db8::1]:64738\"]\nsha256_hex = \"{SHA256_B}\"\n"
        ),
        format!(
            "schema_version = 1\n[entries.\"example.com:064738\"]\nsha256_hex = \"{SHA256_A}\"\n[entries.\"example.com:64738\"]\nsha256_hex = \"{SHA256_B}\"\n"
        ),
    ];
    for dup in dup_toml_cases {
        let err = TofuCertStore::from_toml_str(&dup, Path::new("trusted_certs.toml"))
            .expect_err(&format!("duplicate TOML endpoint must fail: {dup}"));
        assert!(matches!(err, EmumbleError::ConfigParse { .. }));
    }

    let dup_json_cases = [
        format!(
            r#"{{"schema_version":1,"entries":{{"example.com:64738":{{"sha256_hex":"{SHA256_A}"}},"example.com:64738":{{"sha256_hex":"{SHA256_B}"}}}}}}"#
        ),
        format!(
            r#"{{"schema_version":1,"entries":{{"Example.COM:64738":{{"sha256_hex":"{SHA256_A}"}},"example.com:64738":{{"sha256_hex":"{SHA256_B}"}}}}}}"#
        ),
    ];
    for dup in dup_json_cases {
        assert!(
            serde_json::from_str::<TofuCertStore>(&dup).is_err(),
            "duplicate JSON endpoint must fail: {dup}"
        );
    }
}

#[test]
fn lookup_trust_mismatch_replace_touch_and_remove_semantics() {
    let mut store = TofuCertStore::new();
    let ep = ServerEndpointKey::new("voice.example.com", 64738).expect("ep");
    let raw_unnormalized_ep = ServerEndpointKey {
        host: "  VOICE.example.com ".to_owned(),
        port: 64738,
    };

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

    let mut cert_a_later = cert_a.clone();
    cert_a_later.first_seen_unix = 9999;
    cert_a_later.last_seen_unix = 2500;
    store
        .trust_new(ep.clone(), cert_a_later)
        .expect("idempotent trust");
    let after_idem = store.get(&ep).expect("present");
    assert_eq!(after_idem.first_seen_unix, 1000);
    assert_eq!(after_idem.last_seen_unix, 2500);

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

    let old = store
        .replace_trusted(ep.clone(), cert_b.clone())
        .expect("replace")
        .expect("had previous");
    assert_eq!(old.sha256_hex, SHA256_A);
    assert_eq!(store.get(&ep), Some(&cert_b));
    assert_eq!(store.iter().count(), 1);

    assert_eq!(store.remove(&ep), Some(cert_b));
    assert!(store.is_empty());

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
