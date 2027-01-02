//! Integration tests for mutual TLS client auth, terminal errors, and transient reconnects.

use std::sync::Arc;
use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, ConnectionPhase, NoopUiWaker};
use emumble_core::ids::IdentityId;
use emumble_mumble::identity::{
    ClientKeyAlgorithm, IdentityFormat, generate_self_signed_identity, load_identity_for_tls,
};
use emumble_mumble::{
    InMemoryTofuStore, LiveMumbleClient, LiveMumbleConfig, MumbleClient, MumbleConnectRequest,
    NoopClientIdentityProvider, TofuTrustStore,
};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;
use rustls::RootCertStore;
use tokio::sync::mpsc;

use crate::mock_server::MockMumbleServer;

fn fast_config(backoff: Vec<Duration>) -> LiveMumbleConfig {
    LiveMumbleConfig {
        connect_timeout: Duration::from_secs(3),
        ping_timeout: Duration::from_secs(1),
        metrics_interval: Duration::from_millis(200),
        reconnect_backoff: backoff,
        ..LiveMumbleConfig::default()
    }
}

#[tokio::test]
async fn client_certificate_mutual_tls_auth_via_injected_provider() {
    let generated =
        generate_self_signed_identity("MutualAlice", ClientKeyAlgorithm::EcdsaP256, None).unwrap();
    let loaded = load_identity_for_tls(&generated.pem_bundle, IdentityFormat::Pem, None).unwrap();
    let expected_client_der = loaded.chain[0].as_ref().to_vec();

    let mut roots = RootCertStore::empty();
    roots.add(loaded.chain[0].clone()).unwrap();

    let server = Arc::new(MockMumbleServer::start_live(Some(roots)).await);
    let endpoint = server.endpoint();
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &server.cert_details.to_summary())
        .unwrap();

    let srv_task = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let mut conn = server.accept_tls().await.expect("mutual TLS accepted");
            assert_eq!(conn.peer_certs.len(), 1);
            assert_eq!(conn.peer_certs[0], expected_client_der);
            conn.complete_login(&server, 21, 72_000, "<b>Welcome</b>")
                .await;
            let _ = conn.recv_frame().await;
        }
    });

    let id_key = IdentityId::parse("alice-cert").unwrap();
    let id_expected = id_key.clone();
    let (tx, _rx) = mpsc::unbounded_channel();
    let client = LiveMumbleClient::with_identity_callback(
        store,
        Arc::new(move |id| {
            if id == &id_expected {
                Ok(Some(loaded.clone()))
            } else {
                Ok(None)
            }
        }),
        tx,
        Arc::new(NoopUiWaker),
        fast_config(vec![]),
    )
    .unwrap();

    client
        .connect(MumbleConnectRequest::new(endpoint, "MutualAlice").with_identity(id_key))
        .await
        .expect("mutual TLS connect succeeds");
    assert_eq!(client.phase(), ConnectionPhase::Connected);
    client.disconnect().await.unwrap();
    srv_task.await.unwrap();
}

#[tokio::test]
async fn server_reject_and_self_ban_are_terminal_with_no_reconnect() {
    let server = Arc::new(MockMumbleServer::start_live(None).await);
    let endpoint = server.endpoint();
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &server.cert_details.to_summary())
        .unwrap();

    let srv_task = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            // 1. Server Reject on initial connect
            let mut c1 = server.accept_tls().await.unwrap();
            let _ = c1.read_auth().await;
            c1.send_msg(
                MessageType::Reject,
                &proto::Reject {
                    r#type: Some(proto::reject::RejectType::WrongServerPw as i32),
                    reason: Some("bad password".to_owned()),
                },
            )
            .await;

            // 2. Self UserRemove { ban: true } after ServerSync
            let mut c2 = server.accept_tls().await.unwrap();
            c2.complete_login(&server, 33, 72_000, "<b>Welcome</b>")
                .await;
            c2.send_msg(
                MessageType::UserRemove,
                &proto::UserRemove {
                    session: 33,
                    actor: Some(0),
                    reason: Some("banned".to_owned()),
                    ban: Some(true),
                    ..Default::default()
                },
            )
            .await;
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    });

    let (tx, mut rx) = mpsc::unbounded_channel();
    let client = LiveMumbleClient::new(
        store,
        Arc::new(NoopClientIdentityProvider),
        tx,
        Arc::new(NoopUiWaker),
        fast_config(vec![Duration::from_millis(10), Duration::from_millis(20)]),
    )
    .unwrap();

    // Reject is terminal
    let err = client
        .connect(MumbleConnectRequest::new(endpoint.clone(), "alice"))
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("bad password")));
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    while let Ok(ev) = rx.try_recv() {
        assert_ne!(
            ev,
            AppEvent::ConnectionStateChanged(ConnectionPhase::Reconnecting)
        );
    }

    // Self ban is terminal
    client
        .connect(MumbleConnectRequest::new(endpoint, "alice"))
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(!remain.is_zero(), "timed out waiting for Disconnected");
        let ev = tokio::time::timeout(remain, rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_ne!(
            ev,
            AppEvent::ConnectionStateChanged(ConnectionPhase::Reconnecting)
        );
        if ev == AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnected) {
            break;
        }
    }
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    srv_task.await.unwrap();
}

#[tokio::test]
async fn transient_drop_reconnects_and_disconnect_cancels_backoff_promptly() {
    let server = Arc::new(MockMumbleServer::start_live(None).await);
    let endpoint = server.endpoint();
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &server.cert_details.to_summary())
        .unwrap();

    let srv_task = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            // 1. Initial connection drops TCP immediately after login
            let mut c1 = server.accept_tls().await.unwrap();
            c1.complete_login(&server, 44, 72_000, "<b>Welcome</b>")
                .await;
            drop(c1);

            // 2. Reconnect succeeds
            let mut c2 = server.accept_tls().await.unwrap();
            c2.complete_login(&server, 45, 72_000, "<b>Welcome</b>")
                .await;
            let _ = c2.recv_frame().await;
        }
    });

    let (tx, mut rx) = mpsc::unbounded_channel();
    let client = LiveMumbleClient::new(
        store.clone(),
        Arc::new(NoopClientIdentityProvider),
        tx,
        Arc::new(NoopUiWaker),
        fast_config(vec![Duration::from_millis(20), Duration::from_millis(40)]),
    )
    .unwrap();

    client
        .connect(MumbleConnectRequest::new(endpoint.clone(), "reconn"))
        .await
        .unwrap();

    let mut saw_reconnecting = false;
    let mut saw_resynced = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while !(saw_reconnecting && saw_resynced) {
        let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(!remain.is_zero(), "timed out waiting for reconnect");
        let ev = tokio::time::timeout(remain, rx.recv())
            .await
            .unwrap()
            .unwrap();
        match ev {
            AppEvent::ConnectionStateChanged(ConnectionPhase::Reconnecting) => {
                saw_reconnecting = true;
            }
            AppEvent::ServerSynced(s) if s.own_session == 45 => {
                saw_resynced = true;
            }
            _ => {}
        }
    }
    assert_eq!(client.phase(), ConnectionPhase::Connected);
    client.disconnect().await.unwrap();
    srv_task.await.unwrap();

    // Now verify disconnect() cancels a 30s backoff promptly
    let server2 = Arc::new(MockMumbleServer::start_live(None).await);
    let ep2 = server2.endpoint();
    store
        .trust_or_replace(&ep2, &server2.cert_details.to_summary())
        .unwrap();
    let srv2_task = tokio::spawn({
        let server2 = Arc::clone(&server2);
        async move {
            let mut c = server2.accept_tls().await.unwrap();
            c.complete_login(&server2, 1, 72_000, "<b>Welcome</b>")
                .await;
            drop(c);
        }
    });

    let (tx2, mut rx2) = mpsc::unbounded_channel();
    let client2 = LiveMumbleClient::new(
        store,
        Arc::new(NoopClientIdentityProvider),
        tx2,
        Arc::new(NoopUiWaker),
        fast_config(vec![Duration::from_secs(30)]),
    )
    .unwrap();
    client2
        .connect(MumbleConnectRequest::new(ep2, "cancel-me"))
        .await
        .unwrap();

    // Wait until Reconnecting phase is entered
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(2), rx2.recv())
            .await
            .unwrap()
            .unwrap();
        if ev == AppEvent::ConnectionStateChanged(ConnectionPhase::Reconnecting) {
            break;
        }
    }

    let started = Instant::now();
    client2.disconnect().await.unwrap();
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "disconnect must cancel 30s backoff immediately, took {:?}",
        started.elapsed()
    );
    assert_eq!(client2.phase(), ConnectionPhase::Disconnected);
    srv2_task.await.unwrap();
}
