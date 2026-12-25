use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emumble_core::events::{ConnectionPhase, NoopUiWaker};
use emumble_core::ids::ServerEndpointKey;
use emumble_mumble::identity::{
    ClientKeyAlgorithm, IdentityError, IdentityFormat, generate_self_signed_identity,
    load_identity_for_tls,
};
use emumble_mumble::query::{
    LEGACY_PING_RESPONSE_LEN, PROTO_PING_HEADER, decode_ping_response, ping_server_udp,
};
use emumble_mumble::tls::cert_parse::{TlsCertParseError, extract_cert_details};
use emumble_mumble::tls::tofu::{
    InMemoryTofuStore, SessionPinSet, TofuServerCertVerifier, build_protocol_cert_verifier,
};
use emumble_mumble::{
    LiveMumbleClient, LiveMumbleConfig, MumbleClient, MumbleConnectRequest,
    NoopClientIdentityProvider, TofuResolution,
};
use mumble_client_protocol::{MumbleVersion, ServerCert, udp_proto};
use prost::Message;
use rcgen::{CertificateParams, KeyPair, SanType};
use rustls::client::danger::ServerCertVerifier;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use time::{Duration as TimeDuration, OffsetDateTime};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;

#[test]
fn malformed_certs_and_empty_chains_fail_cleanly_without_panicking() {
    let garbage_inputs: &[&[u8]] = &[
        &[],
        &[0x00],
        &[0x30, 0x82, 0x01, 0x00],
        b"-----BEGIN CERTIFICATE-----\ngarbage\n-----END CERTIFICATE-----\n",
        &[0xff; 128],
    ];
    let endpoint = ServerEndpointKey::new("127.0.0.1", 64738).unwrap();
    let store = Arc::new(InMemoryTofuStore::new());
    let pins: SessionPinSet = Arc::new(Mutex::new(HashSet::new()));
    let verifier = TofuServerCertVerifier::new(endpoint.clone(), store.clone(), pins.clone());
    let sname = ServerName::try_from("127.0.0.1".to_owned()).unwrap();

    for raw in garbage_inputs {
        let res = extract_cert_details(raw);
        if raw.is_empty() {
            assert!(matches!(res, Err(TlsCertParseError::EmptyDer)));
        } else {
            assert!(res.is_err());
        }
        let der = CertificateDer::from((*raw).to_vec());
        assert!(
            verifier
                .verify_server_cert(&der, &[], &sname, &[], UnixTime::now())
                .is_err()
        );
    }

    let (proto_verifier, pending) = build_protocol_cert_verifier(endpoint, store, pins);
    let empty_chain_cert = ServerCert {
        chain: Vec::new(),
        sha1_hex: String::new(),
        sha256_hex: String::new(),
        issuer: None,
        valid_from: None,
        valid_until: None,
        pem: String::new(),
    };
    assert!(!proto_verifier(&empty_chain_cert));
    assert!(pending.lock().unwrap().is_none());
}

#[test]
fn pkcs12_and_pem_boundary_corrupt_empty_and_wrong_passphrase() {
    let generated =
        generate_self_signed_identity("BoundaryUser", ClientKeyAlgorithm::EcdsaP256, Some("pw"))
            .unwrap();
    let p12 = generated.pkcs12_bundle.as_deref().unwrap();

    // Empty password None vs Some("") on passphrase-protected p12
    assert!(matches!(
        load_identity_for_tls(p12, IdentityFormat::Pkcs12, None),
        Err(IdentityError::Pkcs12(_))
    ));
    assert!(matches!(
        load_identity_for_tls(p12, IdentityFormat::Pkcs12, Some("")),
        Err(IdentityError::Pkcs12(_))
    ));

    // Corrupted / truncated PKCS#12 and PEM
    assert!(
        load_identity_for_tls(&p12[..p12.len() / 2], IdentityFormat::Pkcs12, Some("pw")).is_err()
    );
    assert!(load_identity_for_tls(b"not-a-p12", IdentityFormat::Pkcs12, None).is_err());
    assert!(matches!(
        load_identity_for_tls(
            b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n",
            IdentityFormat::Pem,
            None
        ),
        Err(IdentityError::Pem(_)
            | IdentityError::MissingCertificate
            | IdentityError::MissingPrivateKey)
    ));

    // Cert-only PEM (missing private key)
    let pem_str = std::str::from_utf8(&generated.pem_bundle).unwrap();
    let cert_only = pem_str.split("-----BEGIN PRIVATE KEY-----").next().unwrap();
    assert!(matches!(
        load_identity_for_tls(cert_only.as_bytes(), IdentityFormat::Pem, None),
        Err(IdentityError::MissingPrivateKey)
    ));

    // Unencrypted p12 rejects wrong explicit passphrase
    let unenc = generated.export_pkcs12(Some("")).unwrap();
    assert!(load_identity_for_tls(&unenc, IdentityFormat::Pkcs12, Some("")).is_ok());
    assert!(load_identity_for_tls(&unenc, IdentityFormat::Pkcs12, None).is_ok());
    assert!(load_identity_for_tls(&unenc, IdentityFormat::Pkcs12, Some("wrong")).is_err());
}

#[tokio::test]
async fn accept_once_does_not_persist_across_new_client_instances() {
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::default();
    params.subject_alt_names = vec![SanType::DnsName("wrong.local".try_into().unwrap())];
    let now = OffsetDateTime::now_utc();
    params.not_before = now - TimeDuration::days(10);
    params.not_after = now - TimeDuration::days(1); // expired
    let cert = params.self_signed(&key).unwrap();
    let cert_der = cert.der().clone();
    let sha = extract_cert_details(cert_der.as_ref()).unwrap().sha256_hex;
    let key_der = rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into());

    let server_cfg = Arc::new(
        rustls::ServerConfig::builder_with_provider(Arc::new(
            emumble_mumble::tls::default_crypto_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key_der)
        .unwrap(),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let endpoint = ServerEndpointKey::new("127.0.0.1", port).unwrap();

    let srv = tokio::spawn(async move {
        for _ in 0..3 {
            let (tcp, _) = listener.accept().await.unwrap();
            let acceptor = tokio_rustls::TlsAcceptor::from(Arc::clone(&server_cfg));
            let _ = acceptor.accept(tcp).await;
        }
    });

    let shared_store = Arc::new(InMemoryTofuStore::new());
    let (tx1, _rx1) = mpsc::unbounded_channel();
    let c1 = LiveMumbleClient::new(
        shared_store.clone(),
        Arc::new(NoopClientIdentityProvider),
        tx1,
        Arc::new(NoopUiWaker),
        LiveMumbleConfig::default(),
    )
    .unwrap();
    let _ = c1
        .connect(MumbleConnectRequest::new(endpoint.clone(), "u1"))
        .await
        .unwrap_err();
    assert_eq!(c1.phase(), ConnectionPhase::TofuPromptRequired);
    // accept_once inserts into c1.session_pins only (and fails handshake at Mumble login because mock doesn't speak Mumble, which is fine — pin was recorded)
    let _ = c1
        .resolve_tofu(TofuResolution::accept_once(endpoint.clone(), sha))
        .await;
    assert!(shared_store.is_empty());

    // Brand new client instance sharing the same store MUST still trigger TOFU prompt
    let (tx2, _rx2) = mpsc::unbounded_channel();
    let c2 = LiveMumbleClient::new(
        shared_store,
        Arc::new(NoopClientIdentityProvider),
        tx2,
        Arc::new(NoopUiWaker),
        LiveMumbleConfig::default(),
    )
    .unwrap();
    let _ = c2
        .connect(MumbleConnectRequest::new(endpoint, "u2"))
        .await
        .unwrap_err();
    assert_eq!(c2.phase(), ConnectionPhase::TofuPromptRequired);
    c1.disconnect().await.unwrap();
    c2.disconnect().await.unwrap();
    srv.abort();
}

#[tokio::test]
async fn udp_ping_malformed_truncated_wrong_echo_and_exact_24_byte_protobuf_ping() {
    // Malformed / truncated / wrong echo
    assert_eq!(decode_ping_response(&[], 1, 5), None);
    assert_eq!(decode_ping_response(&[0; 11], 1, 5), None);
    assert_eq!(decode_ping_response(&[1, 0xff, 0xff], 1, 5), None);

    // Exact 24-byte Mumble 1.5+ protobuf Ping response MUST decode (not be swallowed by legacy 24-byte check)!
    let echo: u64 = 0x0011_2233_4455_6677;
    let msg = udp_proto::Ping {
        timestamp: echo,
        request_extended_information: false,
        server_version_v2: MumbleVersion::new(1, 5, 735).to_v2(),
        user_count: 0,
        max_user_count: 100,
        max_bandwidth_per_user: 72_000,
    };
    let mut pkt = vec![PROTO_PING_HEADER];
    msg.encode(&mut pkt).unwrap();
    assert_eq!(pkt.len(), LEGACY_PING_RESPONSE_LEN);

    let decoded = decode_ping_response(&pkt, echo, 12);
    assert!(
        decoded.is_some(),
        "24-byte protobuf udp_proto::Ping response must not be rejected by legacy 24-byte branch"
    );
    let info = decoded.unwrap();
    assert_eq!(info.version, "1.5.735");
    assert_eq!(info.max_users, 100);
    assert_eq!(info.allowed_bandwidth, 72_000);

    // Also test live UDP server ignoring garbage + wrong-echo packets before valid reply
    let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = sock.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let mut buf = [0u8; 256];
        let (len, peer) = sock.recv_from(&mut buf).await.unwrap();
        // Send truncated garbage & wrong echo first
        let _ = sock.send_to(&[0x00, 0x01, 0x02], peer).await;
        let _ = sock.send_to(&[0xff; 24], peer).await;
        if len >= 12 {
            // Drain second packet if proto+legacy sent
            let mut drain = [0u8; 64];
            let _ = sock.try_recv_from(&mut drain);
        }
        // Reply with 24-byte valid protobuf ping using echo from proto query if header == 1
        let mut out = vec![PROTO_PING_HEADER];
        if buf[0] == PROTO_PING_HEADER {
            let req = udp_proto::Ping::decode(&buf[1..len]).unwrap();
            udp_proto::Ping {
                timestamp: req.timestamp,
                request_extended_information: false,
                server_version_v2: MumbleVersion::new(1, 5, 735).to_v2(),
                user_count: 0,
                max_user_count: 50,
                max_bandwidth_per_user: 72_000,
            }
            .encode(&mut out)
            .unwrap();
        }
        let _ = sock.send_to(&out, peer).await;
    });

    let ep = ServerEndpointKey::new("127.0.0.1", port).unwrap();
    let res = ping_server_udp(&ep, Duration::from_millis(400)).await;
    let _ = srv.await;
    assert!(
        res.is_ok(),
        "live ping failed on 24-byte protobuf response: {res:?}"
    );
}
