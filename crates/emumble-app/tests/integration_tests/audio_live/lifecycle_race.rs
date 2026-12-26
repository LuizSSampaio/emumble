use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::{ConfigTofuStore, LiveServices, NoopShortcutHost, init_tls_provider};
use emumble_app::state::AppState;
use emumble_audio::{AudioDeviceInfo, AudioDirection, MockAudioHal};
use emumble_core::config::ServerBookmark;
use emumble_core::{BackendCommand, ConfigStore, ConnectionPhase, NoticeLevel, ServerId, UserKey};
use emumble_mumble::{LiveMumbleConfig, TofuTrustStore};

use super::mock_mumble_tls::MockTlsMumbleServer;
use crate::helpers::{CountingWaker, TempDirGuard, isolated_paths, wait_until};

const RACE_WAIT_TIMEOUT: Duration = Duration::from_secs(10);

#[test]
fn rapid_connect_disconnect_connect_preserves_second_bookmark_and_session() {
    let _ = init_tls_provider();
    let srv_a = MockTlsMumbleServer::start("alice_a", None);
    let srv_b = MockTlsMumbleServer::start("bob_b", None);

    let temp = TempDirGuard::new("emumble-rapid-switch");
    let paths = isolated_paths(temp.path());
    let bm1 = ServerId::parse("bm-1").expect("bm1");
    let bm2 = ServerId::parse("bm-2").expect("bm2");
    let mut bookmark_one =
        ServerBookmark::new("One", srv_a.endpoint.host(), "tester").expect("bm1");
    bookmark_one.id = bm1.clone();
    bookmark_one.port = srv_a.endpoint.port();
    let mut bookmark_two =
        ServerBookmark::new("Two", srv_b.endpoint.host(), "tester").expect("bm2");
    bookmark_two.id = bm2.clone();
    bookmark_two.port = srv_b.endpoint.port();
    let mut store = ConfigStore::open(paths).expect("open store");
    store.add_bookmark(bookmark_one).expect("add bm1");
    store.add_bookmark(bookmark_two).expect("add bm2");
    let store = Arc::new(Mutex::new(store));

    let tofu = ConfigTofuStore::new(Arc::clone(&store));
    tofu.trust_or_replace(&srv_a.endpoint, &srv_a.cert_summary)
        .expect("trust a");
    tofu.trust_or_replace(&srv_b.endpoint, &srv_b.cert_summary)
        .expect("trust b");

    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::from_config_store_with_audio(
        Arc::clone(&store),
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(Arc::new(MockAudioHal::new())),
        Arc::new(NoopShortcutHost),
    )
    .expect("build LiveServices");

    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services.clone()),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    // Connect bm1 first.
    handle
        .send_command(BackendCommand::Connect {
            bookmark_id: Some(bm1.clone()),
            endpoint: srv_a.endpoint.clone(),
            username: "tester".to_owned(),
            password: None,
            identity_id: None,
        })
        .expect("connect bm1");
    assert!(
        wait_until(RACE_WAIT_TIMEOUT, || {
            let _ = handle.drain_events(&mut ui);
            ui.connection_phase == ConnectionPhase::Connected
                && ui.users.values().any(|u| u.name == "alice_a")
        }),
        "timed out waiting for bm1: phase={:?} users={:?} bm={:?} notices={:?}",
        ui.connection_phase,
        ui.users.values().map(|u| &u.name).collect::<Vec<_>>(),
        services.audio_bridge.active_bookmark_id(),
        ui.notifications
    );
    assert_eq!(services.audio_bridge.active_bookmark_id(), Some(bm1));

    // Rapid Disconnect -> Connect(bm2) back-to-back without waiting.
    handle
        .send_command(BackendCommand::Disconnect)
        .expect("disconnect");
    handle
        .send_command(BackendCommand::Connect {
            bookmark_id: Some(bm2.clone()),
            endpoint: srv_b.endpoint.clone(),
            username: "tester".to_owned(),
            password: None,
            identity_id: None,
        })
        .expect("connect bm2");

    assert!(
        wait_until(RACE_WAIT_TIMEOUT, || {
            let _ = handle.drain_events(&mut ui);
            ui.connection_phase == ConnectionPhase::Connected
                && ui.users.values().any(|u| u.name == "bob_b")
        }),
        "timed out waiting for bm2: phase={:?} users={:?} bm={:?} srv_b_conns={} notices={:?}",
        ui.connection_phase,
        ui.users.values().map(|u| &u.name).collect::<Vec<_>>(),
        services.audio_bridge.active_bookmark_id(),
        srv_b.connect_count.load(Ordering::Relaxed),
        ui.notifications
    );
    // Settle briefly and ensure bm2 remains connected and active_bookmark_id was never clobbered.
    thread::sleep(Duration::from_millis(60));
    let _ = handle.drain_events(&mut ui);
    assert_eq!(ui.connection_phase, ConnectionPhase::Connected);
    assert_eq!(services.audio_bridge.active_bookmark_id(), Some(bm2));
    assert!(ui.users.values().any(|u| u.name == "bob_b"));
    assert!(!ui.users.values().any(|u| u.name == "alice_a"));
    assert!(srv_a.connect_count.load(Ordering::Relaxed) >= 1);
    assert!(srv_b.connect_count.load(Ordering::Relaxed) >= 1);

    bridge.shutdown();
}

#[test]
fn non_bookmarked_disconnect_clears_overrides_and_partial_stream_stays_degraded() {
    let _ = init_tls_provider();
    let srv = MockTlsMumbleServer::start("alice", None);
    let temp = TempDirGuard::new("emumble-nonbm-clear");
    let store = Arc::new(Mutex::new(
        ConfigStore::open(isolated_paths(temp.path())).expect("open store"),
    ));
    ConfigTofuStore::new(Arc::clone(&store))
        .trust_or_replace(&srv.endpoint, &srv.cert_summary)
        .expect("trust");

    // Partial hardware: output present, input missing!
    let hal = Arc::new(MockAudioHal::empty());
    hal.add_device(AudioDeviceInfo {
        id: "spk-only".to_owned(),
        name: "Speakers Only".to_owned(),
        direction: AudioDirection::Output,
        is_default: true,
        sample_rate_hz: 48_000,
        channels: 2,
    });

    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::from_config_store_with_audio(
        Arc::clone(&store),
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(hal),
        Arc::new(NoopShortcutHost),
    )
    .expect("build LiveServices");

    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services.clone()),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    // Connect without a bookmark (`bookmark_id: None`) and verify partial stream-start degrades.
    handle
        .send_command(BackendCommand::Connect {
            bookmark_id: None,
            endpoint: srv.endpoint.clone(),
            username: "tester".to_owned(),
            password: None,
            identity_id: None,
        })
        .expect("connect");
    assert!(
        wait_until(RACE_WAIT_TIMEOUT, || {
            let _ = handle.drain_events(&mut ui);
            ui.connection_phase == ConnectionPhase::Connected
                && ui.audio_health.as_ref().is_some_and(|h| {
                    h.degraded && h.playback_active && !h.capture_active && h.last_error.is_some()
                })
                && ui
                    .notifications
                    .iter()
                    .any(|(l, m)| *l == NoticeLevel::Warning && m.contains("unavailable"))
        }),
        "timed out waiting for degraded partial stream: phase={:?} audio_health={:?} notices={:?}",
        ui.connection_phase,
        ui.audio_health,
        ui.notifications
    );

    // Wait > 2 telemetry intervals (~90 ms) and confirm telemetry does NOT clear degraded flag!
    thread::sleep(Duration::from_millis(90));
    let _ = handle.drain_events(&mut ui);
    let health = ui.audio_health.as_ref().expect("health");
    assert!(
        health.degraded,
        "partial start must stay degraded: {health:?}"
    );
    assert!(health.last_error.is_some());

    // Apply session-only participant override while bookmark_id is None.
    let bob = UserKey::name("bob").expect("bob");
    handle
        .send_command(BackendCommand::SetParticipantGainMillis {
            user: bob.clone(),
            gain_millis: 1750,
        })
        .expect("set gain");
    assert!(
        wait_until(RACE_WAIT_TIMEOUT, || {
            let _ = handle.drain_events(&mut ui);
            services
                .audio
                .mixer_snapshot()
                .channels
                .iter()
                .any(|c| c.user == bob && (c.gain - 1.75).abs() < 0.01)
        }),
        "timed out waiting for session gain: channels={:?}",
        services.audio.mixer_snapshot().channels
    );

    // Disconnect (`None -> None`) must clear session-only overrides from engine!
    handle
        .send_command(BackendCommand::Disconnect)
        .expect("disconnect");
    assert!(
        wait_until(RACE_WAIT_TIMEOUT, || {
            let _ = handle.drain_events(&mut ui);
            ui.connection_phase == ConnectionPhase::Disconnected
                && services.audio.mixer_snapshot().channels.is_empty()
        }),
        "timed out waiting for disconnect override clear: phase={:?} channels={:?} audio_health={:?} notices={:?}",
        ui.connection_phase,
        services.audio.mixer_snapshot().channels,
        ui.audio_health,
        ui.notifications
    );

    bridge.shutdown();
}
