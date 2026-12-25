//! Unit tests for [`LiveMumbleClient`], config, cancellation, and disconnected error paths.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use emumble_core::config::audio::AudioSettings;
use emumble_core::error::EmumbleError;
use emumble_core::events::{
    AppEvent, BackendCommand, ConnectionPhase, NoopUiWaker, NoticeLevel, UiWaker,
};
use emumble_core::ids::{IdentityId, ServerEndpointKey};
use tokio::sync::mpsc;

use super::config::CancelSignal;
use super::{LiveMumbleClient, LiveMumbleConfig};
use crate::tls::tofu::InMemoryTofuStore;
use crate::traits::{
    MumbleClient, MumbleConnectRequest, MumbleSessionControl, NoopClientIdentityProvider,
    TofuResolution,
};

struct CountingWaker(AtomicUsize);

impl UiWaker for CountingWaker {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn sample_endpoint() -> ServerEndpointKey {
    ServerEndpointKey::new("127.0.0.1", 64738).expect("valid endpoint")
}

#[test]
fn live_client_initial_state_and_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<LiveMumbleClient>();

    let (tx, _rx) = mpsc::unbounded_channel();
    let client = LiveMumbleClient::new(
        Arc::new(InMemoryTofuStore::new()),
        Arc::new(NoopClientIdentityProvider),
        tx,
        Arc::new(NoopUiWaker),
        LiveMumbleConfig::default(),
    )
    .expect("live client");

    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    assert!(client.server_snapshot().is_none());
    assert_eq!(client.suggest_config_frames_seen(), 0);
    let dbg = format!("{client:?}");
    assert!(dbg.contains("LiveMumbleClient"));
    assert!(dbg.contains("[REDACTED]"));
}

#[tokio::test]
async fn live_client_rejects_invalid_request_and_missing_identity_without_reconnecting() {
    let waker = Arc::new(CountingWaker(AtomicUsize::new(0)));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let client = LiveMumbleClient::new(
        Arc::new(InMemoryTofuStore::new()),
        Arc::new(NoopClientIdentityProvider),
        tx,
        waker.clone(),
        LiveMumbleConfig::default(),
    )
    .expect("live client");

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

    let missing_id = IdentityId::parse("missing-id").unwrap();
    let err = client
        .connect(MumbleConnectRequest::new(sample_endpoint(), "alice").with_identity(missing_id))
        .await
        .expect_err("missing identity must fail");
    assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("not found")));
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    assert!(waker.0.load(Ordering::SeqCst) >= 2);
}

#[tokio::test]
async fn live_client_resolve_tofu_without_pending_and_disconnected_commands() {
    let (tx, _rx) = mpsc::unbounded_channel();
    let client = LiveMumbleClient::new(
        Arc::new(InMemoryTofuStore::new()),
        Arc::new(NoopClientIdentityProvider),
        tx,
        Arc::new(NoopUiWaker),
        LiveMumbleConfig::default(),
    )
    .expect("live client");

    let err = client
        .resolve_tofu(TofuResolution::accept_once(sample_endpoint(), "aabb"))
        .await
        .expect_err("no pending tofu");
    assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("no pending TOFU")));

    // Server session commands return InvalidState when disconnected.
    let err = client
        .dispatch_session_command(&BackendCommand::JoinChannel { channel_id: 1 })
        .expect_err("disconnected join_channel must fail");
    assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("Disconnected")));

    // Local voice settings commands succeed even before connecting.
    MumbleSessionControl::set_active_voice_target(&client, 4).expect("set target");
    MumbleSessionControl::set_voice_jitter_target_ms(&client, 60).expect("set jitter");
    MumbleSessionControl::apply_audio_settings(&client, &AudioSettings::default())
        .expect("apply audio settings");

    client.disconnect().await.expect("disconnect when idle ok");
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
}

#[tokio::test]
async fn cancel_signal_wakes_immediately_even_if_cancelled_before_wait() {
    let signal = Arc::new(CancelSignal::new());
    signal.cancel();
    tokio::time::timeout(Duration::from_millis(50), signal.wait())
        .await
        .expect("pre-cancelled signal must resolve immediately");

    let signal2 = Arc::new(CancelSignal::new());
    let waiter = {
        let s = Arc::clone(&signal2);
        tokio::spawn(async move { s.wait().await })
    };
    tokio::task::yield_now().await;
    signal2.cancel();
    tokio::time::timeout(Duration::from_millis(50), waiter)
        .await
        .expect("waiter must wake immediately")
        .expect("task join");
}

#[tokio::test]
async fn resolve_tofu_accept_once_inserts_canonical_session_pin_key() {
    use std::sync::Mutex;

    use crate::tls::tofu::PendingTofuSlot;
    use crate::traits::PendingTofuChallenge;
    use emumble_core::events::TrustedServerCertSummary;

    let (tx, _rx) = mpsc::unbounded_channel();
    let client = LiveMumbleClient::new(
        Arc::new(InMemoryTofuStore::new()),
        Arc::new(NoopClientIdentityProvider),
        tx,
        Arc::new(NoopUiWaker),
        LiveMumbleConfig {
            connect_timeout: Duration::from_millis(50),
            ..LiveMumbleConfig::default()
        },
    )
    .expect("live client");

    let non_canonical = ServerEndpointKey {
        host: "LOCALHOST".to_owned(),
        port: 1,
    };
    let canonical = ServerEndpointKey::new("localhost", 1).unwrap();
    let sha = "aa".repeat(32);

    let pending_slot: PendingTofuSlot = Arc::new(Mutex::new(Some((
        PendingTofuChallenge {
            endpoint: canonical.clone(),
            cert: TrustedServerCertSummary {
                sha256_hex: sha.clone(),
                sha1_hex: None,
                subject: None,
                issuer: None,
                valid_from: None,
                valid_until: None,
            },
            previous_sha256: None,
        },
        Vec::new(),
    ))));
    let gen_id = client.core.current_generation();
    let _ = client.core.handle_certificate_rejected(
        gen_id,
        MumbleConnectRequest::new(non_canonical.clone(), "alice"),
        &pending_slot,
        None,
    );

    // Will fail to TCP connect to port 1, but must insert canonical endpoint into session_pins first.
    let _ = client
        .resolve_tofu(TofuResolution::accept_once(non_canonical, sha.clone()))
        .await;

    let pins = client.core.session_pins.lock().unwrap();
    assert!(pins.contains(&(canonical, sha)));
}
