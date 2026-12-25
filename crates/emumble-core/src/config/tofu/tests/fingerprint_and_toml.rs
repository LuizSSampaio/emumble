use std::path::Path;

use super::super::{TofuCertStore, TrustedServerCert, normalize_sha1_hex, normalize_sha256_hex};
use super::{SHA1_A, SHA256_A, SHA256_B, colon_format};
use crate::error::EmumbleError;
use crate::ids::ServerEndpointKey;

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

    // Empty store round-trip.
    let empty = TofuCertStore::new();
    let empty_toml = empty
        .to_toml_string(Path::new("trusted_certs.toml"))
        .expect("empty toml");
    let empty_decoded = TofuCertStore::from_toml_str(&empty_toml, Path::new("trusted_certs.toml"))
        .expect("empty roundtrip");
    assert!(empty_decoded.value.is_empty());

    // Duplicate normalized endpoints rejected in TOML.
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

    // Exact and normalized duplicate endpoints rejected in JSON.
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
