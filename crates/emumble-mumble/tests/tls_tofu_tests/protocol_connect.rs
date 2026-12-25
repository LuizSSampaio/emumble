//! Mutual TLS client cert auth and `mumble-client-protocol` TOFU connect tests.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emumble_core::ids::ServerEndpointKey;
use emumble_mumble::identity::{ClientKeyAlgorithm, generate_self_signed_identity};
use emumble_mumble::tls::cert_parse::extract_cert_details;
use emumble_mumble::tls::tofu::{
    InMemoryTofuStore, SessionPinSet, TofuServerCertVerifier, TofuTrustStore,
    build_protocol_cert_verifier,
};
use emumble_mumble::tls::{
    build_client_config_with_client_auth_cert, default_crypto_provider, server_name_from_endpoint,
};
use mumble_client_protocol::framing::{Frame, MessageType};
use mumble_client_protocol::{ConnectConfig, ConnectError, MumbleVersion, proto};
use rustls::server::WebPkiClientVerifier;
use rustls::{RootCertStore, ServerConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::{TlsAcceptor, TlsConnector};

use super::tofu_handshake::make_server_cert;

#[tokio::test]
async fn live_tls_client_cert_auth_and_protocol_connect_tofu() {
    let client_id =
        generate_self_signed_identity("ClientAlice", ClientKeyAlgorithm::EcdsaP256, None).unwrap();
    let (client_chain, client_key) = client_id.to_tls_parts();

    let (srv_cert, srv_key) = make_server_cert("mumble-mock", "localhost", false);
    let srv_details = extract_cert_details(srv_cert.as_ref()).unwrap();

    // Server verifies client certificate against client's self-signed root
    let mut roots = RootCertStore::empty();
    roots.add(client_chain[0].clone()).unwrap();
    let client_verifier = WebPkiClientVerifier::builder_with_provider(
        Arc::new(roots),
        Arc::new(default_crypto_provider()),
    )
    .build()
    .unwrap();
    let server_cfg = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(default_crypto_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_client_cert_verifier(client_verifier)
            .with_single_cert(vec![srv_cert], srv_key)
            .unwrap(),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let endpoint = ServerEndpointKey::new("127.0.0.1", addr.port()).unwrap();
    let acceptor = TlsAcceptor::from(server_cfg);

    // 1. Verify mutual TLS handshake via build_client_config_with_client_auth_cert
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &srv_details.to_summary())
        .unwrap();
    let pins: SessionPinSet = Arc::new(Mutex::new(HashSet::new()));
    let verifier = Arc::new(TofuServerCertVerifier::new(
        endpoint.clone(),
        store.clone(),
        pins.clone(),
    ));
    let client_cfg = Arc::new(
        build_client_config_with_client_auth_cert(verifier, client_chain, client_key).unwrap(),
    );

    let srv_handle = tokio::spawn({
        let acceptor = acceptor.clone();
        async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut tls = acceptor.accept(tcp).await.expect("mutual TLS succeeds");
            let mut buf = [0u8; 4];
            tls.read_exact(&mut buf).await.unwrap();
            assert_eq!(&buf, b"ping");
            listener
        }
    });

    let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
    let mut client_tls = TlsConnector::from(client_cfg)
        .connect(server_name_from_endpoint(&endpoint).unwrap(), tcp)
        .await
        .unwrap();
    client_tls.write_all(b"ping").await.unwrap();
    client_tls.flush().await.unwrap();
    let listener = srv_handle.await.unwrap();

    // 2. Verify build_protocol_cert_verifier rejects unknown then accepts pinned connect
    let empty_store = Arc::new(InMemoryTofuStore::new());
    let (proto_verifier, pending) =
        build_protocol_cert_verifier(endpoint.clone(), empty_store.clone(), pins.clone());

    let srv_task = tokio::spawn(async move {
        let (tcp1, _) = listener.accept().await.unwrap();
        let _ = acceptor.accept(tcp1).await;

        let (tcp2, _) = listener.accept().await.unwrap();
        let mut tls = acceptor.accept(tcp2).await.unwrap();
        let mut buf = vec![0u8; 1024];
        let _ = tls.read(&mut buf).await.unwrap();

        let mut out = bytes::BytesMut::new();
        Frame::from_message(
            MessageType::Version,
            &proto::Version {
                version_v2: Some(MumbleVersion::new(1, 5, 0).to_v2()),
                ..Default::default()
            },
        )
        .encode(&mut out);
        Frame::from_message(
            MessageType::ChannelState,
            &proto::ChannelState {
                channel_id: Some(0),
                name: Some("Root".to_owned()),
                ..Default::default()
            },
        )
        .encode(&mut out);
        Frame::from_message(
            MessageType::ServerSync,
            &proto::ServerSync {
                session: Some(42),
                welcome_text: Some("Welcome".to_owned()),
                ..Default::default()
            },
        )
        .encode(&mut out);
        tls.write_all(&out).await.unwrap();
        tls.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
    });

    let err = mumble_client_protocol::connect(ConnectConfig {
        host: "127.0.0.1".to_owned(),
        port: addr.port(),
        username: "ClientAlice".to_owned(),
        password: None,
        tokens: Vec::new(),
        identity: Some(client_id.to_client_identity()),
        verify_cert: proto_verifier,
        login_timeout: Duration::from_secs(3),
    })
    .await
    .err()
    .expect("unknown cert must be rejected");
    assert!(matches!(err, ConnectError::CertificateRejected(_)));
    let (challenge, _) = pending.lock().unwrap().take().expect("challenge");

    empty_store
        .trust_or_replace(&endpoint, &challenge.cert)
        .unwrap();
    let (proto_verifier_ok, _) = build_protocol_cert_verifier(endpoint, empty_store, pins);
    let conn = mumble_client_protocol::connect(ConnectConfig {
        host: "127.0.0.1".to_owned(),
        port: addr.port(),
        username: "ClientAlice".to_owned(),
        password: None,
        tokens: Vec::new(),
        identity: Some(client_id.to_client_identity()),
        verify_cert: proto_verifier_ok,
        login_timeout: Duration::from_secs(3),
    })
    .await
    .expect("pinned server cert + client cert connects");
    assert_eq!(conn.handle.with_state(|s| s.session), Some(42));
    conn.handle.disconnect();
    let _ = srv_task.await;
}
