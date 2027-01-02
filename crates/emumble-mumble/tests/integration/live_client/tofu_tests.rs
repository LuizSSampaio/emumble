//! Integration tests for TOFU suspend/resume, `accept_once`, `accept_and_remember`, mismatch, and reject.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, ConnectionPhase, UiWaker};
use emumble_mumble::{
    InMemoryTofuStore, LiveMumbleClient, LiveMumbleConfig, MumbleClient, MumbleConnectRequest,
    NoopClientIdentityProvider, TofuResolution,
};
use tokio::sync::mpsc;

use crate::mock_server::MockMumbleServer;

struct CountingWaker(AtomicUsize);

impl UiWaker for CountingWaker {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn fast_config() -> LiveMumbleConfig {
    LiveMumbleConfig {
        connect_timeout: Duration::from_secs(3),
        ping_timeout: Duration::from_secs(1),
        metrics_interval: Duration::from_millis(100),
        reconnect_backoff: vec![Duration::from_millis(15), Duration::from_millis(30)],
        ..LiveMumbleConfig::default()
    }
}

fn drain_events(rx: &mut mpsc::UnboundedReceiver<AppEvent>) -> Vec<AppEvent> {
    let mut out = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        out.push(ev);
    }
    out
}

#[tokio::test]
async fn unknown_cert_tofu_accept_once_resumes_with_credentials_and_disconnect_forgets_pin() {
    let server = Arc::new(MockMumbleServer::start_live(None).await);
    let endpoint = server.endpoint();
    let expected_sha = server.cert_details.sha256_hex.clone();

    let srv_task = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            // 1. Rejected during unknown TOFU probe
            let _ = server.accept_tls().await;
            // 2. Resumed connection after accept_once
            let mut conn2 = server.accept_tls().await.expect("tls2");
            let auth = conn2
                .complete_login(&server, 11, 72_000, "<b>Welcome</b>")
                .await;
            assert_eq!(auth.username.as_deref(), Some("alice"));
            assert_eq!(auth.password.as_deref(), Some("hunter2"));
            assert_eq!(auth.tokens, vec!["vip-token".to_owned()]);
            assert_eq!(auth.opus, Some(true));
            let _ = conn2.recv_frame().await;
            // 3. Subsequent fresh connect after disconnect must fail TOFU again
            let _ = server.accept_tls().await;
        }
    });

    let store = Arc::new(InMemoryTofuStore::new());
    let waker = Arc::new(CountingWaker(AtomicUsize::new(0)));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let client = LiveMumbleClient::new(
        store.clone(),
        Arc::new(NoopClientIdentityProvider),
        tx,
        waker.clone(),
        fast_config(),
    )
    .unwrap();

    let req = MumbleConnectRequest::new(endpoint.clone(), "alice")
        .with_password("hunter2")
        .with_access_tokens(vec!["vip-token".to_owned()]);

    let err = client.connect(req.clone()).await.unwrap_err();
    assert!(matches!(err, EmumbleError::Protocol(_)));
    assert_eq!(client.phase(), ConnectionPhase::TofuPromptRequired);
    assert!(client.state().pending_tofu.is_some());

    let events = drain_events(&mut rx);
    assert!(events.iter().any(|e| matches!(
        e,
        AppEvent::ConnectionStateChanged(ConnectionPhase::TofuPromptRequired)
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AppEvent::TofuChallenge {
            endpoint: ep,
            cert,
            previous_sha256: None,
        } if ep == &endpoint && cert.sha256_hex == expected_sha
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AppEvent::TofuCertDetails {
            endpoint: ep,
            sha256_hex,
            san,
        } if ep == &endpoint
            && sha256_hex == &expected_sha
            && san.iter().any(|s| s == "DNS:mock.mumble.local")
    )));

    // Resume via accept_once
    client
        .resolve_tofu(TofuResolution::accept_once(
            endpoint.clone(),
            expected_sha.clone(),
        ))
        .await
        .expect("accept_once resumes and connects");

    assert_eq!(client.phase(), ConnectionPhase::Connected);
    assert!(store.is_empty(), "accept_once must not persist to store");
    let snap = client.server_snapshot().expect("server snapshot");
    assert_eq!(snap.own_session, 11);

    let events2 = drain_events(&mut rx);
    assert!(events2.iter().any(|e| matches!(
        e,
        AppEvent::ConnectionStateChanged(ConnectionPhase::Connected)
    )));
    assert!(
        events2
            .iter()
            .any(|e| matches!(e, AppEvent::ServerSynced(s) if s.own_session == 11))
    );
    assert!(waker.0.load(Ordering::SeqCst) >= 4);

    // Explicit disconnect clears session-only pin
    client.disconnect().await.expect("disconnect");
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);

    // Fresh connect must prompt TOFU again
    let _ = client.connect(req).await.unwrap_err();
    assert_eq!(client.phase(), ConnectionPhase::TofuPromptRequired);
    client.disconnect().await.unwrap();
    srv_task.await.unwrap();
}

#[tokio::test]
async fn tofu_remember_reconnect_mismatch_and_reject() {
    let mut server = MockMumbleServer::start_live(None).await;
    let endpoint = server.endpoint();
    let sha1 = server.cert_details.sha256_hex.clone();

    let store = Arc::new(InMemoryTofuStore::new());
    let (tx, mut rx) = mpsc::unbounded_channel();
    let client = LiveMumbleClient::new(
        store.clone(),
        Arc::new(NoopClientIdentityProvider),
        tx,
        Arc::new(CountingWaker(AtomicUsize::new(0))),
        fast_config(),
    )
    .unwrap();

    // Use sequential tasks with server accept loop
    let listener_task = tokio::spawn(async move {
        // Conn 1: TOFU fail
        let _ = server.accept_tls().await;
        // Conn 2: accept_and_remember resume
        let mut c2 = server.accept_tls().await.unwrap();
        c2.complete_login(&server, 5, 64_000, "<b>Welcome</b>")
            .await;
        let _ = c2.recv_frame().await;
        // Conn 3: fresh reconnect with zero TOFU prompt
        let mut c3 = server.accept_tls().await.unwrap();
        c3.complete_login(&server, 6, 64_000, "<b>Welcome</b>")
            .await;
        let _ = c3.recv_frame().await;
        // Rotate server cert -> Conn 4 triggers mismatch
        let sha2 = server
            .rotate_cert("RotatedMumble", "rotated.local")
            .sha256_hex;
        let _ = server.accept_tls().await;
        (server, sha2)
    });

    let req = MumbleConnectRequest::new(endpoint.clone(), "bob");
    let _ = client.connect(req.clone()).await.unwrap_err();
    assert_eq!(client.phase(), ConnectionPhase::TofuPromptRequired);

    client
        .resolve_tofu(TofuResolution::accept_and_remember(
            endpoint.clone(),
            sha1.clone(),
        ))
        .await
        .expect("accept_and_remember connects");
    assert_eq!(client.phase(), ConnectionPhase::Connected);
    assert!(store.get(&endpoint).is_some());
    client.disconnect().await.unwrap();

    // 2. Reconnect succeeds with zero TOFU prompt
    let _ = drain_events(&mut rx);
    client
        .connect(req.clone())
        .await
        .expect("remembered cert connects without prompt");
    let evs = drain_events(&mut rx);
    assert!(
        !evs.iter()
            .any(|e| matches!(e, AppEvent::TofuChallenge { .. }))
    );
    client.disconnect().await.unwrap();

    // Wait for server rotation & Conn 4
    // Give server task time? Actually connect() runs synchronously against accept_tls so it syncs!
    let _ = client.connect(req).await.unwrap_err();
    let (_server, sha2) = listener_task.await.unwrap();

    assert_eq!(client.phase(), ConnectionPhase::TofuPromptRequired);
    let evs = drain_events(&mut rx);
    assert!(evs.iter().any(|e| matches!(
        e,
        AppEvent::TofuChallenge {
            previous_sha256: Some(prev),
            cert,
            ..
        } if prev == &sha1 && cert.sha256_hex == sha2
    )));

    // 3. Reject clears pending TOFU and returns TofuRejected
    let err = client
        .resolve_tofu(TofuResolution::reject(endpoint, sha2))
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("rejected")));
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    assert!(client.state().pending_tofu.is_none());
}
