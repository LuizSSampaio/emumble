use emumble_app::state::{AppState, MAX_NOTIFICATIONS, PendingTofuChallenge};
use emumble_core::{AppEvent, ConnectionPhase, NoticeLevel};

use crate::helpers::{sample_cert, sample_endpoint};

#[test]
fn app_state_defaults_and_view_helpers() {
    fn assert_bounds<T: Clone + std::fmt::Debug + Default + PartialEq + Eq + 'static>() {}
    assert_bounds::<AppState>();

    let mut state = AppState::default();
    assert_eq!(state.connection_phase, ConnectionPhase::Disconnected);
    assert!(!state.is_connected());
    assert!(state.pending_tofu.is_none());
    assert!(state.notifications.is_empty());
    assert!(!state.backend_ready);

    let expected_labels = [
        (ConnectionPhase::Disconnected, "Disconnected"),
        (ConnectionPhase::Connecting, "Connecting"),
        (
            ConnectionPhase::TofuPromptRequired,
            "Certificate verification required",
        ),
        (ConnectionPhase::Connected, "Connected"),
        (ConnectionPhase::Reconnecting, "Reconnecting"),
        (ConnectionPhase::Disconnecting, "Disconnecting"),
    ];
    for (phase, label) in expected_labels {
        state.connection_phase = phase;
        assert_eq!(state.status_label(), label);
        assert_eq!(state.is_connected(), phase == ConnectionPhase::Connected);
    }

    // Smoke-build element tree without invoking GPU or windowing.
    state.backend_ready = true;
    state.pending_tofu = Some(PendingTofuChallenge {
        endpoint: sample_endpoint(),
        cert: sample_cert("abcdef0123456789"),
        previous_sha256: Some("0011223344556677".to_owned()),
    });
    state.push_notification(NoticeLevel::Warning, "test notice".to_owned());
    let _el = emumble_app::state::render(&state);
}

#[test]
fn app_state_apply_event_deduplication() {
    let mut state = AppState::default();

    assert!(state.apply_event(AppEvent::BackendReady));
    assert!(!state.apply_event(AppEvent::BackendReady));

    assert!(!state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Disconnected
    )));
    assert!(state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Connecting
    )));
    assert!(!state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Connecting
    )));

    let challenge_event = AppEvent::TofuChallenge {
        endpoint: sample_endpoint(),
        cert: sample_cert("aabbccdd"),
        previous_sha256: None,
    };
    assert!(state.apply_event(challenge_event.clone()));
    assert_eq!(state.connection_phase, ConnectionPhase::TofuPromptRequired);
    assert!(state.pending_tofu.is_some());
    assert!(!state.apply_event(challenge_event));

    let changed_challenge = AppEvent::TofuChallenge {
        endpoint: sample_endpoint(),
        cert: sample_cert("11223344"),
        previous_sha256: Some("aabbccdd".to_owned()),
    };
    assert!(state.apply_event(changed_challenge));

    // Leaving TofuPromptRequired clears pending_tofu.
    assert!(state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Disconnected
    )));
    assert!(state.pending_tofu.is_none());

    // Stale pending_tofu cleared even on same-phase transition away from TofuPromptRequired.
    state.pending_tofu = Some(PendingTofuChallenge {
        endpoint: sample_endpoint(),
        cert: sample_cert("deadbeef"),
        previous_sha256: None,
    });
    assert!(state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::Disconnected
    )));
    assert!(state.pending_tofu.is_none());

    // TofuPromptRequired without a challenge sets phase cleanly.
    assert!(state.apply_event(AppEvent::ConnectionStateChanged(
        ConnectionPhase::TofuPromptRequired
    )));
    assert_eq!(state.connection_phase, ConnectionPhase::TofuPromptRequired);
    assert!(state.pending_tofu.is_none());
}

#[test]
fn app_state_notifications_bounded_fifo_and_equality() {
    let mut state = AppState::default();
    let total = MAX_NOTIFICATIONS + 25;
    for i in 0..total {
        let changed = state.apply_event(AppEvent::Notification {
            level: NoticeLevel::Info,
            message: format!("msg-{i}"),
        });
        assert!(changed);
    }

    assert_eq!(state.notifications.len(), MAX_NOTIFICATIONS);
    assert_eq!(state.notifications.first().unwrap().1, "msg-25");
    assert_eq!(
        state.notifications.last().unwrap().1,
        format!("msg-{}", total - 1)
    );

    let mut cloned = state.clone();
    assert_eq!(state, cloned);
    cloned.notifications[0].1 = "different".to_owned();
    assert_ne!(state, cloned);

    // Identical notifications at capacity remain bounded and still return true.
    let mut same = AppState::default();
    for _ in 0..MAX_NOTIFICATIONS + 5 {
        assert!(same.apply_event(AppEvent::Notification {
            level: NoticeLevel::Info,
            message: "repeat".to_owned(),
        }));
    }
    assert_eq!(same.notifications.len(), MAX_NOTIFICATIONS);
}
