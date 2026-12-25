//! Event, TOFU challenge, and reentrancy tests for [`StubMumbleClient`].

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use emumble_core::error::EmumbleError;
use emumble_core::events::{
    AppEvent, ConnectionPhase, NoopUiWaker, NoticeLevel, TrustedServerCertSummary, UiWaker,
};
use emumble_core::ids::ServerEndpointKey;
use tokio::sync::mpsc;

use super::{CountingWaker, sample_endpoint};
use crate::traits::{MumbleClient, MumbleConnectRequest, StubMumbleClient, TofuResolution};

struct ReentrantStateWaker {
    client: std::sync::OnceLock<Arc<StubMumbleClient>>,
    reads: AtomicUsize,
}

impl UiWaker for ReentrantStateWaker {
    fn wake(&self) {
        if let Some(client) = self.client.get() {
            let _ = client.state();
            self.reads.fetch_add(1, Ordering::SeqCst);
        }
    }
}

fn sample_cert(sha256_hex: &str) -> TrustedServerCertSummary {
    TrustedServerCertSummary {
        sha256_hex: sha256_hex.to_owned(),
        sha1_hex: None,
        subject: Some("CN=mumble.example.com".to_owned()),
        issuer: Some("CN=mumble.example.com".to_owned()),
        valid_from: None,
        valid_until: None,
    }
}

#[tokio::test]
async fn stub_connect_emits_honest_events_and_wakes_ui() {
    let waker = Arc::new(CountingWaker(AtomicUsize::new(0)));
    let (tx, mut rx) = mpsc::channel(8);
    let client = StubMumbleClient::with_events(waker.clone(), tx);

    let err = client
        .connect(MumbleConnectRequest::new(sample_endpoint(), "alice"))
        .await
        .expect_err("stub connect must return Err");
    assert!(matches!(err, EmumbleError::Protocol(_)));
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    assert!(client.state().last_error.is_some());
    assert!(waker.0.load(Ordering::SeqCst) >= 3);

    let ev1 = rx.try_recv().expect("connecting event");
    let ev2 = rx.try_recv().expect("warning event");
    let ev3 = rx.try_recv().expect("disconnected event");
    assert_eq!(
        ev1,
        AppEvent::ConnectionStateChanged(ConnectionPhase::Connecting)
    );
    assert!(matches!(
        ev2,
        AppEvent::Notification {
            level: NoticeLevel::Warning,
            ..
        }
    ));
    assert_eq!(
        ev3,
        AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnected)
    );
}

#[tokio::test]
async fn stub_connect_invalid_username_returns_error_without_connecting() {
    let (tx, mut rx) = mpsc::channel(4);
    let client = StubMumbleClient::with_events(Arc::new(NoopUiWaker), tx);

    let err = client
        .connect(MumbleConnectRequest::new(sample_endpoint(), "   "))
        .await
        .expect_err("invalid username must fail");
    assert!(matches!(err, EmumbleError::Protocol(_)));
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    assert!(matches!(
        rx.try_recv().unwrap(),
        AppEvent::Notification {
            level: NoticeLevel::Error,
            ..
        }
    ));
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn stub_event_sink_full_and_closed_do_not_panic_or_block() {
    let waker = Arc::new(CountingWaker(AtomicUsize::new(0)));
    let (tx, rx) = mpsc::channel(1);
    tx.try_send(AppEvent::BackendReady).unwrap();
    let client = StubMumbleClient::with_events(waker.clone(), tx);

    let err = client
        .connect(MumbleConnectRequest::new(sample_endpoint(), "alice"))
        .await
        .expect_err("stub connect returns Err");
    assert!(matches!(err, EmumbleError::Protocol(_)));
    assert!(waker.0.load(Ordering::SeqCst) >= 3);
    drop(rx);

    let err = client
        .connect(MumbleConnectRequest::new(sample_endpoint(), "alice"))
        .await
        .expect_err("closed sink still returns Err");
    assert!(matches!(err, EmumbleError::Protocol(_)));
}

#[tokio::test]
async fn stub_tofu_challenge_accept_reject_mismatch_and_missing() {
    let endpoint = sample_endpoint();
    let other = ServerEndpointKey::new("other.example.com", 64738).unwrap();
    let (tx, mut rx) = mpsc::channel(16);
    let client = StubMumbleClient::with_events(Arc::new(NoopUiWaker), tx);

    // No pending challenge.
    let err = client
        .resolve_tofu(TofuResolution::accept_once(endpoint.clone(), "aa:bb"))
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("no pending TOFU")));

    client.queue_stub_tofu_challenge(endpoint.clone(), sample_cert("aa:bb:cc:dd"), None);
    assert_eq!(client.phase(), ConnectionPhase::TofuPromptRequired);

    // Wrong endpoint keeps challenge pending.
    let err = client
        .resolve_tofu(TofuResolution::accept_once(other, "aabbccdd"))
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("no pending TOFU")));
    assert!(client.state().pending_tofu.is_some());

    // Invalid hex keeps challenge pending.
    let err = client
        .resolve_tofu(TofuResolution::accept_once(endpoint.clone(), "zz"))
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("hexadecimal")));
    assert!(client.state().pending_tofu.is_some());

    // Mismatch keeps challenge pending.
    let err = client
        .resolve_tofu(TofuResolution::accept_once(endpoint.clone(), "00112233"))
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("mismatch")));
    assert!(client.state().pending_tofu.is_some());

    // Reject clears challenge and disconnects.
    let err = client
        .resolve_tofu(TofuResolution::reject(endpoint.clone(), "AA:BB:CC:DD"))
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("rejected")));
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    assert!(client.state().pending_tofu.is_none());

    // Accept normalizes colon/uppercase, clears challenge, and honestly stays Disconnected.
    client.queue_stub_tofu_challenge(
        endpoint.clone(),
        sample_cert("aa:bb:cc:dd"),
        Some("11223344".to_owned()),
    );
    let err = client
        .resolve_tofu(TofuResolution::accept_and_remember(endpoint, "AA:BB:CC:DD"))
        .await
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("not yet implemented")));
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    assert!(client.state().pending_tofu.is_none());

    let mut saw_tofu_challenge = false;
    while let Ok(ev) = rx.try_recv() {
        if matches!(ev, AppEvent::TofuChallenge { .. }) {
            saw_tofu_challenge = true;
        }
    }
    assert!(saw_tofu_challenge);
}

#[tokio::test]
async fn stub_waker_may_reentrantly_read_state_without_deadlock() {
    let waker = Arc::new(ReentrantStateWaker {
        client: std::sync::OnceLock::new(),
        reads: AtomicUsize::new(0),
    });
    let client = Arc::new(StubMumbleClient::with_waker(waker.clone()));
    let _ = waker.client.set(client.clone());

    let _ = client
        .connect(MumbleConnectRequest::new(sample_endpoint(), "alice"))
        .await;
    assert!(waker.reads.load(Ordering::SeqCst) >= 3);
}
