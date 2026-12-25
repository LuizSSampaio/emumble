//! Unit tests for X.509 certificate parsing and TOFU verification.

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use emumble_core::ids::ServerEndpointKey;
use mumble_client_protocol::ServerCert;
use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair, SanType};
use rustls::client::danger::ServerCertVerifier;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConnection, ServerConfig, ServerConnection};
use time::{Duration, OffsetDateTime};

use crate::tls::cert_parse::{TlsCertParseError, extract_cert_details};
use crate::tls::tofu::{
    InMemoryTofuStore, SessionPinSet, TofuLookup, TofuServerCertVerifier, TofuTrustStore,
    build_protocol_cert_verifier,
};
use crate::tls::{build_client_config, default_crypto_provider};

fn make_cert(
    cn: &str,
    sans: Vec<SanType>,
    not_before: OffsetDateTime,
    not_after: OffsetDateTime,
) -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
    let key = KeyPair::generate().expect("generate key");
    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, cn);
    params.distinguished_name = dn;
    params.subject_alt_names = sans;
    params.not_before = not_before;
    params.not_after = not_after;
    let cert = params.self_signed(&key).expect("self-signed cert");
    (
        cert.der().clone(),
        PrivateKeyDer::Pkcs8(key.serialize_der().into()),
    )
}

#[test]
fn extract_cert_details_parses_hashes_subject_sans_and_validity() {
    let now = OffsetDateTime::now_utc();
    let (der, _) = make_cert(
        "mumble.test",
        vec![
            SanType::DnsName("voice.mumble.test".try_into().unwrap()),
            SanType::IpAddress("192.0.2.10".parse::<IpAddr>().unwrap()),
            SanType::URI("https://mumble.test/info".try_into().unwrap()),
        ],
        now - Duration::days(1),
        now + Duration::days(30),
    );

    let details = extract_cert_details(der.as_ref()).expect("parse cert details");
    assert_eq!(details.sha256_hex.len(), 64);
    assert_eq!(details.sha1_hex.len(), 40);
    assert!(
        details
            .subject
            .as_deref()
            .is_some_and(|s| s.contains("CN=mumble.test"))
    );
    assert_eq!(details.subject, details.issuer);
    assert_eq!(
        details.san,
        vec![
            "DNS:voice.mumble.test",
            "IP:192.0.2.10",
            "URI:https://mumble.test/info",
        ]
    );
    assert!(details.valid_from.is_some());
    assert!(details.valid_until.is_some());

    let summary = details.to_summary();
    assert_eq!(summary.sha256_hex, details.sha256_hex);
    assert_eq!(summary.sha1_hex.as_deref(), Some(details.sha1_hex.as_str()));
    assert_eq!(summary.subject, details.subject);
    assert_eq!(summary.issuer, details.issuer);
    assert_eq!(summary.valid_from, details.valid_from);
    assert_eq!(summary.valid_until, details.valid_until);
}

#[test]
fn extract_cert_details_rejects_empty_corrupt_and_trailing_der() {
    assert!(matches!(
        extract_cert_details(&[]),
        Err(TlsCertParseError::EmptyDer)
    ));
    assert!(matches!(
        extract_cert_details(&[0x30, 0x03, 0x01, 0x01, 0x00]),
        Err(TlsCertParseError::InvalidDer(_))
    ));

    let now = OffsetDateTime::now_utc();
    let (der, _) = make_cert("ok", vec![], now, now + Duration::days(1));
    let mut with_trailing = der.as_ref().to_vec();
    with_trailing.push(0x00);
    assert!(matches!(
        extract_cert_details(&with_trailing),
        Err(TlsCertParseError::TrailingBytes)
    ));
}

#[test]
fn tofu_verifier_handles_unknown_session_pin_match_and_mismatch() {
    let now = OffsetDateTime::now_utc();
    let (cert1, _) = make_cert(
        "srv1",
        vec![SanType::DnsName("wrong-host.invalid".try_into().unwrap())],
        now - Duration::days(30),
        now - Duration::days(1), // expired on purpose
    );
    let details1 = extract_cert_details(cert1.as_ref()).unwrap();

    let (cert2, _) = make_cert("srv2", vec![], now, now + Duration::days(10));
    let details2 = extract_cert_details(cert2.as_ref()).unwrap();

    let endpoint = ServerEndpointKey::new("voice.example.org", 64738).unwrap();
    let store = Arc::new(InMemoryTofuStore::new());
    let pins: SessionPinSet = Arc::new(Mutex::new(HashSet::new()));
    let verifier = TofuServerCertVerifier::new(endpoint.clone(), store.clone(), pins.clone());
    let server_name = ServerName::try_from("voice.example.org".to_owned()).unwrap();

    // Unknown cert -> fail with ApplicationVerificationFailure and record challenge + SANs
    let err = verifier
        .verify_server_cert(&cert1, &[], &server_name, &[], UnixTime::now())
        .unwrap_err();
    assert!(matches!(
        err,
        rustls::Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure)
    ));
    let (challenge, san) = verifier
        .take_pending_challenge()
        .expect("challenge recorded");
    assert_eq!(challenge.endpoint, endpoint);
    assert_eq!(challenge.cert.sha256_hex, details1.sha256_hex);
    assert_eq!(challenge.previous_sha256, None);
    assert_eq!(san, vec!["DNS:wrong-host.invalid"]);

    // Session pin accepts even expired & SAN-mismatched cert
    pins.lock()
        .unwrap()
        .insert((endpoint.clone(), details1.sha256_hex.clone()));
    verifier
        .verify_server_cert(&cert1, &[], &server_name, &[], UnixTime::now())
        .expect("session pin must accept cert");
    pins.lock().unwrap().clear();

    // Persist pin -> Matched
    store
        .trust_or_replace(&endpoint, &details1.to_summary())
        .unwrap();
    assert_eq!(
        store.lookup(&endpoint, &details1.sha256_hex).unwrap(),
        TofuLookup::Matched
    );
    verifier
        .verify_server_cert(&cert1, &[], &server_name, &[], UnixTime::now())
        .expect("persisted pin must accept expired/SAN-mismatched cert");

    // Different cert -> Mismatch with previous_sha256
    let err2 = verifier
        .verify_server_cert(&cert2, &[], &server_name, &[], UnixTime::now())
        .unwrap_err();
    assert!(matches!(
        err2,
        rustls::Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure)
    ));
    let (mismatch_challenge, _) = verifier
        .take_pending_challenge()
        .expect("mismatch recorded");
    assert_eq!(mismatch_challenge.cert.sha256_hex, details2.sha256_hex);
    assert_eq!(
        mismatch_challenge.previous_sha256.as_deref(),
        Some(details1.sha256_hex.as_str())
    );
}

#[test]
fn tofu_verifier_completes_tls_handshake_and_records_protocol_verifier_challenge() {
    let now = OffsetDateTime::now_utc();
    let (cert_der, key_der) = make_cert(
        "expired.selfsigned",
        vec![SanType::DnsName("other.name".try_into().unwrap())],
        now - Duration::days(20),
        now - Duration::days(1), // expired
    );
    let details = extract_cert_details(cert_der.as_ref()).unwrap();

    let server_cfg = ServerConfig::builder_with_provider(Arc::new(default_crypto_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert_der.clone()], key_der)
        .unwrap();

    let endpoint = ServerEndpointKey::new("127.0.0.1", 64738).unwrap();
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &details.to_summary())
        .unwrap();
    let pins: SessionPinSet = Arc::new(Mutex::new(HashSet::new()));
    let verifier = Arc::new(TofuServerCertVerifier::new(
        endpoint.clone(),
        store,
        pins.clone(),
    ));
    let client_cfg = build_client_config(verifier, None).unwrap();

    let mut client = ClientConnection::new(
        Arc::new(client_cfg),
        ServerName::try_from("127.0.0.1".to_owned()).unwrap(),
    )
    .unwrap();
    let mut server = ServerConnection::new(Arc::new(server_cfg)).unwrap();

    while client.is_handshaking() || server.is_handshaking() {
        let mut wire = Vec::new();
        client.write_tls(&mut wire).unwrap();
        let mut slice = wire.as_slice();
        while !slice.is_empty() {
            server.read_tls(&mut slice).unwrap();
            server.process_new_packets().unwrap();
        }
        let mut wire = Vec::new();
        server.write_tls(&mut wire).unwrap();
        let mut slice = wire.as_slice();
        while !slice.is_empty() {
            client.read_tls(&mut slice).unwrap();
            client.process_new_packets().unwrap();
        }
    }

    // Also verify build_protocol_cert_verifier helper
    let empty_store = Arc::new(InMemoryTofuStore::new());
    let (proto_verifier, pending) =
        build_protocol_cert_verifier(endpoint, empty_store.clone(), pins);
    let server_cert = ServerCert {
        chain: vec![cert_der],
        sha1_hex: details.sha1_hex.clone(),
        sha256_hex: details.sha256_hex.clone(),
        issuer: details.issuer.clone(),
        valid_from: details.valid_from.clone(),
        valid_until: details.valid_until.clone(),
        pem: String::new(),
    };
    assert!(!proto_verifier(&server_cert));
    let (recorded, san) = pending.lock().unwrap().take().unwrap();
    assert_eq!(recorded.cert.sha256_hex, details.sha256_hex);
    assert_eq!(san, vec!["DNS:other.name"]);
}
