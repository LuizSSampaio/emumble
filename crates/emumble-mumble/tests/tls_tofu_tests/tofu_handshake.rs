//! Live TLS handshake & TOFU integration tests against `rcgen` mock TLS servers.

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use emumble_core::ids::ServerEndpointKey;
use emumble_mumble::tls::cert_parse::extract_cert_details;
use emumble_mumble::tls::tofu::{
    InMemoryTofuStore, SessionPinSet, TofuServerCertVerifier, TofuTrustStore,
};
use emumble_mumble::tls::{
    build_client_config, default_crypto_provider, server_name_from_endpoint,
};
use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair, SanType};
use rustls::CertificateError;
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use time::{Duration as TimeDuration, OffsetDateTime};
use tokio::net::TcpListener;
use tokio_rustls::{TlsAcceptor, TlsConnector};

pub(crate) fn make_server_cert(
    cn: &str,
    san_dns: &str,
    expired: bool,
) -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
    let key = KeyPair::generate().expect("generate key");
    let now = OffsetDateTime::now_utc();
    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, cn);
    params.distinguished_name = dn;
    params.subject_alt_names = vec![
        SanType::DnsName(san_dns.try_into().unwrap()),
        SanType::IpAddress("127.0.0.1".parse::<IpAddr>().unwrap()),
    ];
    if expired {
        params.not_before = now - TimeDuration::days(30);
        params.not_after = now - TimeDuration::days(1);
    } else {
        params.not_before = now - TimeDuration::days(1);
        params.not_after = now + TimeDuration::days(30);
    }
    let cert = params.self_signed(&key).expect("self-signed");
    (
        cert.der().clone(),
        PrivateKeyDer::Pkcs8(key.serialize_der().into()),
    )
}

#[tokio::test]
async fn live_tls_tofu_unknown_session_pin_remember_mismatch_and_expired_san_mismatch() {
    let (cert1, key1) = make_server_cert("srv1", "mismatched.invalid", true);
    let details1 = extract_cert_details(cert1.as_ref()).unwrap();

    let server_cfg1 = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(default_crypto_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert1.clone()], key1)
            .unwrap(),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let endpoint = ServerEndpointKey::new("127.0.0.1", addr.port()).unwrap();

    let acceptor1 = TlsAcceptor::from(server_cfg1);
    let accept_task = tokio::spawn(async move {
        for _ in 0..3 {
            let (tcp, _) = listener.accept().await.unwrap();
            let acc = acceptor1.clone();
            tokio::spawn(async move {
                let _ = acc.accept(tcp).await;
            });
        }
        listener
    });

    let store = Arc::new(InMemoryTofuStore::new());
    let pins: SessionPinSet = Arc::new(Mutex::new(HashSet::new()));
    let sni = server_name_from_endpoint(&endpoint).unwrap();

    // 1. Unknown server cert -> ApplicationVerificationFailure + PendingTofuChallenge
    let verifier1 = Arc::new(TofuServerCertVerifier::new(
        endpoint.clone(),
        store.clone(),
        pins.clone(),
    ));
    let cfg1 = Arc::new(build_client_config(verifier1.clone(), None).unwrap());
    let tcp1 = tokio::net::TcpStream::connect(addr).await.unwrap();
    let err1 = TlsConnector::from(cfg1)
        .connect(sni.clone(), tcp1)
        .await
        .unwrap_err();
    let rustls_err = err1
        .get_ref()
        .and_then(|e| e.downcast_ref::<rustls::Error>());
    assert!(matches!(
        rustls_err,
        Some(rustls::Error::InvalidCertificate(
            CertificateError::ApplicationVerificationFailure
        ))
    ));
    let (challenge, san) = verifier1.take_pending_challenge().expect("challenge");
    assert_eq!(challenge.previous_sha256, None);
    assert_eq!(challenge.cert.sha256_hex, details1.sha256_hex);
    assert!(san.contains(&"DNS:mismatched.invalid".to_owned()));

    // 2. Session-only pin accepts expired/SAN-mismatched self-signed cert over live TCP+TLS
    pins.lock()
        .unwrap()
        .insert((endpoint.clone(), details1.sha256_hex.clone()));
    let verifier2 = Arc::new(TofuServerCertVerifier::new(
        endpoint.clone(),
        store.clone(),
        pins.clone(),
    ));
    let cfg2 = Arc::new(build_client_config(verifier2, None).unwrap());
    let tcp2 = tokio::net::TcpStream::connect(addr).await.unwrap();
    TlsConnector::from(cfg2)
        .connect(sni.clone(), tcp2)
        .await
        .expect("session pin accepts handshake");
    pins.lock().unwrap().clear();

    // 3. Remembered pin accepts handshake too
    store
        .trust_or_replace(&endpoint, &details1.to_summary())
        .unwrap();
    let verifier3 = Arc::new(TofuServerCertVerifier::new(
        endpoint.clone(),
        store.clone(),
        pins.clone(),
    ));
    let cfg3 = Arc::new(build_client_config(verifier3, None).unwrap());
    let tcp3 = tokio::net::TcpStream::connect(addr).await.unwrap();
    TlsConnector::from(cfg3)
        .connect(sni.clone(), tcp3)
        .await
        .expect("stored pin accepts handshake");

    let listener = accept_task.await.unwrap();

    // 4. Rotated cert triggers TOFU mismatch with previous_sha256
    let (cert2, key2) = make_server_cert("srv2", "rotated.invalid", false);
    let details2 = extract_cert_details(cert2.as_ref()).unwrap();
    let server_cfg2 = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(default_crypto_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert2], key2)
            .unwrap(),
    );
    let acceptor2 = TlsAcceptor::from(server_cfg2);
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let _ = acceptor2.accept(tcp).await;
    });

    let verifier4 = Arc::new(TofuServerCertVerifier::new(endpoint.clone(), store, pins));
    let cfg4 = Arc::new(build_client_config(verifier4.clone(), None).unwrap());
    let tcp4 = tokio::net::TcpStream::connect(addr).await.unwrap();
    assert!(TlsConnector::from(cfg4).connect(sni, tcp4).await.is_err());
    let (mismatch, _) = verifier4.take_pending_challenge().expect("mismatch");
    assert_eq!(mismatch.cert.sha256_hex, details2.sha256_hex);
    assert_eq!(
        mismatch.previous_sha256.as_deref(),
        Some(details1.sha256_hex.as_str())
    );
}
