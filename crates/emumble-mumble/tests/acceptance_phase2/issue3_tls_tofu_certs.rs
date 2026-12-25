//! Acceptance tests for Issue #3: TLS/TOFU verification, accept_once/remember, and MITM detection.

use std::sync::Arc;

use emumble_core::events::{AppEvent, ConnectionPhase};
use emumble_mumble::{
    InMemoryTofuStore, MumbleClient, MumbleConnectRequest, NoopClientIdentityProvider, TofuLookup,
    TofuResolution, TofuTrustStore,
};
use tokio::sync::mpsc;

use super::harness::make_client;
use super::mock_server::{MockMumbleServer, make_server_cert};

fn drain_tofu_events(
    rx: &mut mpsc::UnboundedReceiver<AppEvent>,
) -> (Option<String>, Option<String>, Vec<String>) {
    let mut challenge_sha = None;
    let mut prev_sha = None;
    let mut san = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        match ev {
            AppEvent::TofuChallenge {
                cert,
                previous_sha256,
                ..
            } => {
                challenge_sha = Some(cert.sha256_hex);
                prev_sha = previous_sha256;
            }
            AppEvent::TofuCertDetails { san: s, .. } => san = s,
            _ => {}
        }
    }
    (challenge_sha, prev_sha, san)
}

#[tokio::test]
async fn tofu_expired_san_mismatch_accept_once_vs_remember_and_mitm_detection() {
    // Self-signed + expired + SAN-mismatched cert (no 127.0.0.1 SAN, DNS wrong-host.invalid)
    let (cert, key, bad_details) = make_server_cert("BadServer", "wrong-host.invalid", false, true);
    let server = Arc::new(tokio::sync::Mutex::new(
        MockMumbleServer::start_with_cert(cert, key, bad_details.clone(), None).await,
    ));
    let endpoint = server.lock().await.endpoint();
    let store = Arc::new(InMemoryTofuStore::new());
    let (client, mut rx) = make_client(Arc::clone(&store), Arc::new(NoopClientIdentityProvider));

    // 1. Unknown cert -> TOFU challenge emitted even though cert is expired & SAN-mismatched
    let srv_probe1 = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let guard = server.lock().await;
            let _ = guard.accept_tls().await;
        }
    });
    let err = client
        .connect(MumbleConnectRequest::new(endpoint.clone(), "alice"))
        .await
        .expect_err("unknown cert should pause for TOFU");
    srv_probe1.await.unwrap();
    assert!(err.to_string().contains("TOFU"), "unexpected error: {err}");
    assert_eq!(client.phase(), ConnectionPhase::TofuPromptRequired);
    let (sha, prev, san) = drain_tofu_events(&mut rx);
    assert_eq!(sha.as_deref(), Some(bad_details.sha256_hex.as_str()));
    assert_eq!(prev, None);
    assert!(san.iter().any(|s| s == "DNS:wrong-host.invalid"));

    // 2. accept_once connects without persisting to TofuTrustStore
    let srv_accept = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let guard = server.lock().await;
            let mut conn = guard.accept_tls().await.unwrap();
            conn.complete_login(&guard, 1, 72_000, "hi").await;
            let _ = conn.recv_frame().await;
        }
    });
    client
        .resolve_tofu(TofuResolution::accept_once(
            endpoint.clone(),
            &bad_details.sha256_hex,
        ))
        .await
        .expect("accept_once connects");
    assert_eq!(client.phase(), ConnectionPhase::Connected);
    assert_eq!(
        store.lookup(&endpoint, &bad_details.sha256_hex).unwrap(),
        TofuLookup::Unknown
    );
    client.disconnect().await.unwrap();
    srv_accept.await.unwrap();

    // 3. Reconnect with same cert still challenges, then accept_and_remember persists it
    let srv_probe2 = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let guard = server.lock().await;
            let _ = guard.accept_tls().await;
        }
    });
    let err = client
        .connect(MumbleConnectRequest::new(endpoint.clone(), "alice"))
        .await
        .expect_err("accept_once must not persist");
    srv_probe2.await.unwrap();
    assert!(err.to_string().contains("TOFU"), "unexpected error: {err}");
    let _ = drain_tofu_events(&mut rx);

    let srv_remember = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let guard = server.lock().await;
            let mut conn = guard.accept_tls().await.unwrap();
            conn.complete_login(&guard, 2, 72_000, "remembered").await;
            let _ = conn.recv_frame().await;
        }
    });
    client
        .resolve_tofu(TofuResolution::accept_and_remember(
            endpoint.clone(),
            &bad_details.sha256_hex,
        ))
        .await
        .expect("accept_and_remember connects");
    assert_eq!(
        store.lookup(&endpoint, &bad_details.sha256_hex).unwrap(),
        TofuLookup::Matched
    );
    client.disconnect().await.unwrap();
    srv_remember.await.unwrap();

    // 4. Subsequent connect auto-accepts without prompt
    let srv_auto = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let guard = server.lock().await;
            let mut conn = guard.accept_tls().await.unwrap();
            conn.complete_login(&guard, 3, 72_000, "auto").await;
            let _ = conn.recv_frame().await;
        }
    });
    client
        .connect(MumbleConnectRequest::new(endpoint.clone(), "alice"))
        .await
        .expect("stored TOFU cert auto-accepted");
    client.disconnect().await.unwrap();
    srv_auto.await.unwrap();

    // 5. MITM cert rotation triggers mismatch challenge with previous_sha256 & reject aborts
    let mitm_details = {
        let mut guard = server.lock().await;
        guard.rotate_cert("MitmServer", "mitm.local")
    };
    assert_ne!(mitm_details.sha256_hex, bad_details.sha256_hex);

    let srv_mitm = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let guard = server.lock().await;
            let _ = guard.accept_tls().await;
        }
    });
    let mitm_err = client
        .connect(MumbleConnectRequest::new(endpoint.clone(), "alice"))
        .await
        .expect_err("MITM cert mismatch must suspend");
    srv_mitm.await.unwrap();
    assert!(mitm_err.to_string().contains("TOFU"));
    let (sha2, prev2, _) = drain_tofu_events(&mut rx);
    assert_eq!(sha2.as_deref(), Some(mitm_details.sha256_hex.as_str()));
    assert_eq!(prev2.as_deref(), Some(bad_details.sha256_hex.as_str()));

    let rej_err = client
        .resolve_tofu(TofuResolution::reject(endpoint, &mitm_details.sha256_hex))
        .await
        .expect_err("reject aborts");
    assert!(rej_err.to_string().contains("rejected"));
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
}
