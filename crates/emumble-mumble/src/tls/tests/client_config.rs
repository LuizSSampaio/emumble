//! Unit tests for `TofuTlsConfig`, client config builders, and `server_name_from_endpoint`.

use std::error::Error;
use std::net::Ipv6Addr;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use emumble_core::error::EmumbleError;
use emumble_core::ids::ServerEndpointKey;
use rustls::ClientConnection;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};

use super::{RecordingClientCertResolver, RecordingVerifier};
use crate::tls::{
    TlsConfigError, TofuTlsConfig, build_client_config, build_client_config_with_client_auth_cert,
    server_name_from_endpoint,
};

#[test]
fn build_client_config_wires_custom_tofu_verifier_and_no_client_auth() {
    let verifier = Arc::new(RecordingVerifier::default());
    let cfg = build_client_config(verifier.clone(), None).expect("config builds");
    assert!(!cfg.client_auth_cert_resolver.has_certs());
    assert!(cfg.enable_sni);

    let server_name = ServerName::try_from("mumble.example.com".to_owned()).unwrap();
    let mut conn =
        ClientConnection::new(Arc::new(cfg), server_name).expect("ClientConnection initializes");

    assert!(verifier.supported_schemes_calls.load(Ordering::SeqCst) >= 1);
    assert!(verifier.root_hint_calls.load(Ordering::SeqCst) >= 1);
    assert!(verifier.raw_pk_calls.load(Ordering::SeqCst) >= 1);

    let mut client_hello = Vec::new();
    let written = conn
        .write_tls(&mut client_hello)
        .expect("write ClientHello succeeds");
    assert!(written > 6);
    assert_eq!(client_hello[0], 0x16, "TLS handshake content type");
    assert_eq!(client_hello[5], 0x01, "ClientHello handshake type");
}

#[test]
fn build_client_config_wires_custom_client_cert_resolver() {
    let verifier = Arc::new(RecordingVerifier::default());
    let resolver = Arc::new(RecordingClientCertResolver::default());
    let cfg = build_client_config(verifier, Some(resolver.clone())).expect("config builds");
    assert!(cfg.client_auth_cert_resolver.has_certs());

    let server_name = ServerName::try_from("mumble.example.com".to_owned()).unwrap();
    let _conn =
        ClientConnection::new(Arc::new(cfg), server_name).expect("ClientConnection initializes");

    assert!(resolver.has_certs_calls.load(Ordering::SeqCst) >= 2);
    assert!(resolver.only_raw_pk_calls.load(Ordering::SeqCst) >= 1);
}

#[test]
fn build_client_config_sni_toggle_controls_client_hello() {
    let host = "sni-toggle.emumble.test";
    let needle = host.as_bytes();

    let with_sni = TofuTlsConfig::new(Arc::new(RecordingVerifier::default()))
        .with_sni(true)
        .build()
        .expect("sni=true config builds");
    let mut conn_on = ClientConnection::new(
        Arc::new(with_sni),
        ServerName::try_from(host.to_owned()).unwrap(),
    )
    .expect("conn with sni");
    let mut buf_on = Vec::new();
    conn_on.write_tls(&mut buf_on).unwrap();
    assert!(
        buf_on.windows(needle.len()).any(|w| w == needle),
        "expected SNI hostname in ClientHello when enable_sni=true"
    );

    let without_sni = TofuTlsConfig::new(Arc::new(RecordingVerifier::default()))
        .with_sni(false)
        .build()
        .expect("sni=false config builds");
    let mut conn_off = ClientConnection::new(
        Arc::new(without_sni),
        ServerName::try_from(host.to_owned()).unwrap(),
    )
    .expect("conn without sni");
    let mut buf_off = Vec::new();
    conn_off.write_tls(&mut buf_off).unwrap();
    assert!(
        !buf_off.windows(needle.len()).any(|w| w == needle),
        "did not expect SNI hostname in ClientHello when enable_sni=false"
    );
}

#[test]
fn build_client_config_with_client_auth_cert_rejects_invalid_der() {
    let verifier = Arc::new(RecordingVerifier::default());
    let bad_certs = vec![CertificateDer::from(vec![0x30, 0x00])];
    let bad_key = PrivateKeyDer::Pkcs8(vec![0x30, 0x00].into());
    let err = build_client_config_with_client_auth_cert(verifier, bad_certs, bad_key)
        .expect_err("invalid DER must fail");
    assert!(matches!(err, TlsConfigError::ClientAuthCert(_)));
    assert!(err.source().is_some());
    let core_err: EmumbleError = err.into();
    assert!(matches!(core_err, EmumbleError::Protocol(_)));
}

#[test]
fn server_name_from_endpoint_handles_dns_ipv4_ipv6_and_invalid_dns() {
    let dns = ServerEndpointKey::new("Mumble.Example.COM", 64738).unwrap();
    assert_eq!(
        server_name_from_endpoint(&dns).unwrap(),
        ServerName::try_from("mumble.example.com".to_owned()).unwrap()
    );

    let ipv4 = ServerEndpointKey::new("127.0.0.1", 64738).unwrap();
    assert!(matches!(
        server_name_from_endpoint(&ipv4).unwrap(),
        ServerName::IpAddress(_)
    ));

    let ipv6 = ServerEndpointKey::new("[::1]", 64738).unwrap();
    assert_eq!(
        server_name_from_endpoint(&ipv6).unwrap(),
        ServerName::IpAddress(Ipv6Addr::LOCALHOST.into())
    );

    let ipv6_norm = ServerEndpointKey::new("[2001:0DB8::1]", 64738).unwrap();
    assert_eq!(
        server_name_from_endpoint(&ipv6_norm).unwrap(),
        ServerName::IpAddress("2001:db8::1".parse::<Ipv6Addr>().unwrap().into())
    );

    let invalid = ServerEndpointKey::new("bad!host", 64738).unwrap();
    let err = server_name_from_endpoint(&invalid).expect_err("invalid DNS must fail");
    assert!(matches!(err, TlsConfigError::InvalidServerName { .. }));
}
