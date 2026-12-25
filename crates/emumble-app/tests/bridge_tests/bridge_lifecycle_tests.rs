use std::sync::Arc;

use emumble_app::bridge::{
    BackendHandler, BridgeConfig, BridgeError, CoordinatorControl, EventEmitter, UiBridge,
};
use emumble_app::state::AppState;
use emumble_core::{AppEvent, BackendCommand, ConnectionPhase, NoopUiWaker, NoticeLevel, ServerId};

use crate::helpers::{
    CountingWaker, TEST_WAIT_TIMEOUT, sample_endpoint, wait_for_raw_events, wait_until,
};

#[test]
fn bridge_emits_backend_ready_and_wakes_ui() {
    let waker = Arc::new(CountingWaker::new());
    let bridge = UiBridge::start(waker.clone()).expect("start bridge");
    assert!(waker.wait_for_at_least(1, TEST_WAIT_TIMEOUT));

    let mut state = AppState::default();
    assert!(bridge.handle().drain_events(&mut state));
    assert!(state.backend_ready);
    assert!(!bridge.handle().drain_events(&mut state));
}

#[test]
fn bridge_connect_disconnect_tofu_lifecycle_honest_phase1() {
    let bridge = UiBridge::start(Arc::new(NoopUiWaker)).expect("start bridge");
    let handle = bridge.handle();

    let mut all_events = wait_for_raw_events(&handle, 1, TEST_WAIT_TIMEOUT);
    assert!(all_events.contains(&AppEvent::BackendReady));

    // Invalid endpoint (mutated public field bypassing ServerEndpointKey::new).
    let mut invalid_endpoint = sample_endpoint();
    invalid_endpoint.port = 0;
    handle
        .send_command(BackendCommand::Connect {
            bookmark_id: None,
            endpoint: invalid_endpoint,
            username: "alice".to_owned(),
            password: None,
            identity_id: None,
        })
        .expect("send invalid connect");

    // Invalid username.
    handle
        .send_command(BackendCommand::Connect {
            bookmark_id: None,
            endpoint: sample_endpoint(),
            username: "   ".to_owned(),
            password: None,
            identity_id: None,
        })
        .expect("send blank username connect");

    // Valid connect with secret password.
    let secret = "connect-secret-value-42";
    handle
        .send_command(BackendCommand::Connect {
            bookmark_id: Some(ServerId::new_v4()),
            endpoint: sample_endpoint(),
            username: "alice".to_owned(),
            password: Some(secret.to_owned()),
            identity_id: None,
        })
        .expect("send valid connect");

    // Disconnect while already disconnected.
    handle
        .send_command(BackendCommand::Disconnect)
        .expect("send disconnect");

    // Invalid TOFU hex.
    handle
        .send_command(BackendCommand::TofuDecision {
            endpoint: sample_endpoint(),
            sha256_hex: "xyz".to_owned(),
            remember: true,
            accept: true,
        })
        .expect("send invalid tofu decision");

    // Valid TOFU accept & reject.
    handle
        .send_command(BackendCommand::TofuDecision {
            endpoint: sample_endpoint(),
            sha256_hex: "aabbccdd".to_owned(),
            remember: true,
            accept: true,
        })
        .expect("send accept tofu");
    handle
        .send_command(BackendCommand::TofuDecision {
            endpoint: sample_endpoint(),
            sha256_hex: "aabbccdd".to_owned(),
            remember: false,
            accept: false,
        })
        .expect("send reject tofu");

    // Shutdown command closes bridge.
    handle
        .send_command(BackendCommand::Shutdown)
        .expect("send shutdown");
    assert_eq!(
        handle.send_command(BackendCommand::Disconnect),
        Err(BridgeError::Closed)
    );

    all_events.extend(wait_for_raw_events(&handle, 11, TEST_WAIT_TIMEOUT));
    assert!(wait_until(TEST_WAIT_TIMEOUT, || handle.is_closed()));

    for event in &all_events {
        assert_ne!(
            *event,
            AppEvent::ConnectionStateChanged(ConnectionPhase::Connected),
            "Phase 1 must never emit ConnectionPhase::Connected"
        );
        let debug = format!("{event:?}");
        assert!(!debug.contains(secret), "event leaked password: {debug}");
    }
    assert!(all_events.contains(&AppEvent::ConnectionStateChanged(
        ConnectionPhase::Connecting
    )));
    assert!(all_events.contains(&AppEvent::ConnectionStateChanged(
        ConnectionPhase::Disconnected
    )));
    assert!(all_events.iter().any(|ev| matches!(
        ev,
        AppEvent::Notification {
            level: NoticeLevel::Warning,
            message
        } if message.contains("Phase 1")
    )));
}

#[test]
fn bridge_closed_channel_and_post_shutdown_rejection() {
    struct StopImmediatelyHandler;

    impl BackendHandler for StopImmediatelyHandler {
        fn handle_command(
            &mut self,
            _cmd: BackendCommand,
            _events: &EventEmitter,
        ) -> CoordinatorControl {
            CoordinatorControl::Stop
        }
    }

    // Handler returning CoordinatorControl::Stop closes bridge.
    let stop_bridge = UiBridge::start_with_handler(
        Arc::new(NoopUiWaker),
        BridgeConfig::default(),
        StopImmediatelyHandler,
    )
    .expect("start stop bridge");
    let stop_handle = stop_bridge.handle();
    let _ = wait_for_raw_events(&stop_handle, 1, TEST_WAIT_TIMEOUT);
    stop_handle
        .send_command(BackendCommand::Disconnect)
        .expect("send stop trigger");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || stop_handle.is_closed()));
    assert_eq!(
        stop_handle.send_command(BackendCommand::Disconnect),
        Err(BridgeError::Closed)
    );
    let mut state = AppState::default();
    let _ = stop_handle.drain_events(&mut state);
    assert!(!stop_handle.drain_events(&mut state));

    // Dropped UiBridge with retained BridgeHandle.
    let retained = {
        let bridge = UiBridge::start(Arc::new(NoopUiWaker)).expect("start bridge");
        bridge.handle()
    };
    assert!(retained.is_closed());
    assert_eq!(
        retained.send_command(BackendCommand::Disconnect),
        Err(BridgeError::Closed)
    );
}

#[test]
fn bridge_double_shutdown_and_drop_are_idempotent() {
    let mut bridge = UiBridge::start(Arc::new(NoopUiWaker)).expect("start bridge");
    bridge.shutdown();
    bridge.shutdown();
    assert!(bridge.handle().is_closed());
    drop(bridge);

    let bare = UiBridge::start(Arc::new(NoopUiWaker)).expect("start bare bridge");
    drop(bare);

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build current_thread runtime");
    rt.block_on(async {
        let inside = UiBridge::start(Arc::new(NoopUiWaker)).expect("start inside runtime");
        drop(inside);
    });
}

#[test]
fn bridge_invalid_config_rejected_without_panic() {
    let bad_configs = [
        BridgeConfig {
            command_capacity: 0,
            ..BridgeConfig::default()
        },
        BridgeConfig {
            event_capacity: 0,
            ..BridgeConfig::default()
        },
        BridgeConfig {
            worker_threads: Some(0),
            ..BridgeConfig::default()
        },
    ];

    for config in bad_configs {
        let err = match UiBridge::start_with_config(Arc::new(NoopUiWaker), config) {
            Ok(_) => panic!("expected invalid config to fail"),
            Err(err) => err,
        };
        assert!(
            matches!(err, BridgeError::RuntimeInit(_)),
            "unexpected err: {err:?}"
        );
    }
}
