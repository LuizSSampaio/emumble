use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use emumble_app::bridge::{
    BackendHandler, BridgeConfig, BridgeHandle, CoordinatorControl, EventEmitter, UiBridge,
};
use emumble_app::state::AppState;
use emumble_core::{AppEvent, BackendCommand, ConnectionPhase, UiWaker};

use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, sample_cert, sample_endpoint, wait_until};

#[test]
fn bridge_custom_handler_tofu_challenge_and_waker_counts() {
    struct TofuTestHandler;

    impl BackendHandler for TofuTestHandler {
        fn handle_command(
            &mut self,
            cmd: BackendCommand,
            events: &EventEmitter,
        ) -> CoordinatorControl {
            match cmd {
                BackendCommand::Connect { endpoint, .. } => {
                    events.emit(AppEvent::TofuChallenge {
                        endpoint,
                        cert: sample_cert("deadbeef"),
                        previous_sha256: Some("00112233".to_owned()),
                    });
                    CoordinatorControl::Continue
                }
                BackendCommand::TofuDecision { .. } => {
                    events.emit(AppEvent::ConnectionStateChanged(
                        ConnectionPhase::Disconnected,
                    ));
                    CoordinatorControl::Continue
                }
                BackendCommand::Shutdown => CoordinatorControl::Stop,
                BackendCommand::Disconnect => CoordinatorControl::Continue,
                _ => CoordinatorControl::Continue,
            }
        }
    }

    // 1. set_waker wakes immediately when events are already queued.
    let initial_waker = Arc::new(CountingWaker::new());
    let bridge = UiBridge::start_with_handler(
        initial_waker.clone(),
        BridgeConfig::default(),
        TofuTestHandler,
    )
    .expect("start custom bridge");
    assert!(initial_waker.wait_for_at_least(1, TEST_WAIT_TIMEOUT));

    let late_waker = Arc::new(CountingWaker::new());
    bridge.set_waker(late_waker.clone());
    assert!(
        late_waker.count() >= 1,
        "set_waker should wake when BackendReady is pending"
    );

    // 2. Re-entrant drain_events inside wake() must never deadlock.
    struct ReentrantWaker {
        handle: OnceLock<BridgeHandle>,
        state: Mutex<AppState>,
        wakes: AtomicUsize,
    }

    impl UiWaker for ReentrantWaker {
        fn wake(&self) {
            self.wakes.fetch_add(1, Ordering::Release);
            if let Some(handle) = self.handle.get() {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let _ = handle.drain_events(&mut state);
            }
        }
    }

    let reentrant = Arc::new(ReentrantWaker {
        handle: OnceLock::new(),
        state: Mutex::new(AppState::default()),
        wakes: AtomicUsize::new(0),
    });
    let _ = reentrant.handle.set(bridge.handle());
    bridge.set_waker(reentrant.clone());

    bridge
        .handle()
        .send_command(BackendCommand::Connect {
            bookmark_id: None,
            endpoint: sample_endpoint(),
            username: "alice".to_owned(),
            password: None,
            identity_id: None,
        })
        .expect("send connect");

    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let state = reentrant.state.lock().unwrap_or_else(|e| e.into_inner());
        state.connection_phase == ConnectionPhase::TofuPromptRequired
            && state.pending_tofu.is_some()
            && state.backend_ready
    }));

    bridge
        .handle()
        .send_command(BackendCommand::TofuDecision {
            endpoint: sample_endpoint(),
            sha256_hex: "deadbeef".to_owned(),
            remember: true,
            accept: false,
        })
        .expect("send tofu decision");

    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let state = reentrant.state.lock().unwrap_or_else(|e| e.into_inner());
        state.connection_phase == ConnectionPhase::Disconnected && state.pending_tofu.is_none()
    }));
}

#[test]
fn bridge_drain_events_returns_false_on_empty_and_noop_events() {
    struct DuplicateHandler;

    impl BackendHandler for DuplicateHandler {
        fn handle_command(
            &mut self,
            cmd: BackendCommand,
            events: &EventEmitter,
        ) -> CoordinatorControl {
            if matches!(cmd, BackendCommand::Disconnect) {
                events.emit(AppEvent::BackendReady);
                events.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Disconnected,
                ));
            }
            CoordinatorControl::Continue
        }
    }

    let waker = Arc::new(CountingWaker::new());
    let bridge =
        UiBridge::start_with_handler(waker.clone(), BridgeConfig::default(), DuplicateHandler)
            .expect("start bridge");
    assert!(waker.wait_for_at_least(1, TEST_WAIT_TIMEOUT));

    let mut state = AppState::default();
    assert!(bridge.handle().drain_events(&mut state));
    assert!(!bridge.handle().drain_events(&mut state));

    bridge
        .handle()
        .send_command(BackendCommand::Disconnect)
        .expect("send disconnect");
    assert!(waker.wait_for_at_least(3, TEST_WAIT_TIMEOUT));
    assert!(!bridge.handle().drain_events(&mut state));
}

#[test]
fn bridge_wake_then_drain_and_poll_before_wake_are_race_free() {
    // 1. Immediately draining after wake() observes the emitted state change every time.
    let waker = Arc::new(CountingWaker::new());
    let mut bridge = UiBridge::start(waker.clone()).expect("start bridge");
    let handle = bridge.handle();
    let mut state = AppState::default();
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        handle.drain_events(&mut state) && state.backend_ready
    }));

    for _ in 0..40 {
        let wakes_before = waker.count();
        handle
            .send_command(BackendCommand::Connect {
                bookmark_id: None,
                endpoint: sample_endpoint(),
                username: "alice".to_owned(),
                password: None,
                identity_id: None,
            })
            .expect("send connect");
        assert!(waker.wait_for_at_least(wakes_before + 1, TEST_WAIT_TIMEOUT));
        assert!(
            handle.drain_events(&mut state),
            "drain_events immediately after wake must observe queued event"
        );
        // Drain any remaining events from the Connect transition before the next iteration.
        while handle.drain_events(&mut state) {}
    }
    bridge.shutdown();

    // 2. Polling until BackendReady always observes wake() having already run.
    for _ in 0..20 {
        let start_waker = Arc::new(CountingWaker::new());
        let mut start_bridge = UiBridge::start(start_waker.clone()).expect("start bridge");
        let start_handle = start_bridge.handle();
        let mut start_state = AppState::default();
        assert!(wait_until(TEST_WAIT_TIMEOUT, || {
            let _ = start_handle.drain_events(&mut start_state);
            start_state.backend_ready
        }));
        assert!(
            start_waker.count() >= 1,
            "BackendReady drained before wake() completed"
        );
        start_bridge.shutdown();
    }
}
