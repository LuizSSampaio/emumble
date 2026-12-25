use std::time::{Duration, Instant};

use emumble_core::events::{AppEvent, BackendCommand, ConnectionPhase, NoticeLevel};
use emumble_core::ids::ServerEndpointKey;

use crate::support_app;

// ===========================================================================
// F5: Async-to-UI Bridge (`tokio` <-> `rune`) — Tier 1 (5 tests)
// ===========================================================================

#[test]
fn e2e_t1_f05_01_bridge_exports_and_default_app_state() {
    let state = emumble_app::state::AppState::default();
    assert_eq!(
        support_app::app_state_phase(&state),
        ConnectionPhase::Disconnected
    );
    assert!(!support_app::app_state_backend_ready(&state));

    let mut rt = support_app::build_headless_rune_app_runtime();
    assert_eq!(
        support_app::app_state_phase(&rt.state.app_state),
        ConnectionPhase::Disconnected
    );
    let _ = rt.frame(0.0);
    if let Some(mut bridge) = rt.state.bridge.take() {
        bridge.shutdown();
    }
}

#[test]
fn e2e_t1_f05_02_ui_bridge_starts_tokio_and_delivers_backend_ready() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    let ready =
        harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready);
    assert!(
        ready,
        "UiBridge background tokio runtime must emit AppEvent::BackendReady"
    );
    assert!(
        harness.waker().count() >= 1,
        "UiBridge must invoke UiWaker::wake when delivering BackendReady"
    );
    harness.shutdown().expect("shutdown UiBridge cleanly");
}

#[test]
fn e2e_t1_f05_03_bridge_handle_command_transitions_and_wakes() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(
        harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready),
        "bridge must become ready first"
    );

    let wakes_before = harness.waker().count();
    let endpoint = ServerEndpointKey::new("bridge.example.org", 64738).expect("valid endpoint");
    let cmd = support_app::make_connect_command(endpoint, Some("BridgeSecret".to_string()));

    let send_start = Instant::now();
    harness
        .send(cmd)
        .expect("BridgeHandle::send must accept Connect command");
    assert!(
        send_start.elapsed() < Duration::from_millis(50),
        "sending BackendCommand from UI thread must remain non-blocking"
    );

    assert!(
        harness
            .waker()
            .wait_for_at_least(wakes_before + 1, Duration::from_secs(2)),
        "background tokio runtime must wake UI via UiWaker after handling Connect"
    );

    let changed = harness.poll_into_state();
    assert!(
        changed
            || support_app::app_state_notifications_len(harness.state()) > 0
            || support_app::app_state_phase(harness.state()) != ConnectionPhase::Disconnected,
        "polling after Connect command must observe state transition or notification"
    );

    harness.shutdown().expect("shutdown UiBridge");
}

#[test]
fn e2e_t1_f05_04_poll_drains_events_into_app_state_reports_changed() {
    let mut state = emumble_app::state::AppState::default();
    assert!(support_app::app_state_apply_event(
        &mut state,
        AppEvent::BackendReady
    ));
    assert!(support_app::app_state_backend_ready(&state));

    assert!(support_app::app_state_apply_event(
        &mut state,
        AppEvent::ConnectionStateChanged(ConnectionPhase::Connecting)
    ));
    assert_eq!(
        support_app::app_state_phase(&state),
        ConnectionPhase::Connecting
    );

    assert!(support_app::app_state_apply_event(
        &mut state,
        AppEvent::Notification {
            level: NoticeLevel::Info,
            message: "connected to lobby".to_string(),
        }
    ));
    assert_eq!(support_app::app_state_notifications_len(&state), 1);

    // Also exercise real Rune headless runtime `setup(Waker)` + `poll` frame loop.
    let mut rt = support_app::build_headless_rune_app_runtime();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !rt.state.saw_backend_ready && Instant::now() < deadline {
        let _ = rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        rt.state.saw_backend_ready,
        "Rune headless poll loop must drain AppEvent::BackendReady from UiBridge"
    );
    assert!(rt.state.poll_calls >= 1);
    assert!(
        rt.state
            .setup_wakes
            .load(std::sync::atomic::Ordering::Acquire)
            >= 1
    );

    if let Some(mut bridge) = rt.state.bridge.take() {
        bridge.shutdown();
    }
}

#[test]
fn e2e_t1_f05_05_shutdown_stops_tokio_runtime_cleanly() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    let start = Instant::now();
    let _ = harness.send(BackendCommand::Shutdown);
    harness
        .shutdown()
        .expect("UiBridge::shutdown must join tokio worker cleanly");
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "tokio runtime shutdown exceeded 2s bound: {:?}",
        start.elapsed()
    );
}
