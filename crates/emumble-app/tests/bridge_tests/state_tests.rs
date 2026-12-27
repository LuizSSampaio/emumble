use emumble_app::state::{
    AppState, ChatState, ChatTab, DEFAULT_PANEL_SIZE, MAX_NOTIFICATIONS, MAX_PANEL_SIZE,
    MIN_PANEL_SIZE, PanelAxis, PendingTofuChallenge, UiAction, panel_resize_handle_key,
};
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

#[test]
fn chat_state_history_tabs_unread_and_recall_bounds() {
    let mut chat = ChatState::default();
    assert_eq!(chat.active_tab, ChatTab::Channel(0));
    assert!(!chat.record_incoming(&ChatTab::Channel(0)));
    assert!(chat.record_incoming(&ChatTab::Channel(4)));
    assert!(chat.record_incoming(&ChatTab::Private(7)));
    assert!(chat.record_incoming(&ChatTab::Channel(4)));
    assert_eq!(chat.unread_for(&ChatTab::Channel(4)), 2);
    assert_eq!(chat.unread_total(), 3);
    assert!(chat.switch_tab(ChatTab::Channel(4)));
    assert_eq!(chat.unread_for(&ChatTab::Channel(4)), 0);
    assert!(!chat.switch_tab(ChatTab::Channel(4)));
    chat.mark_read(&ChatTab::Private(7));
    assert_eq!(chat.unread_total(), 0);
    assert_eq!(ChatTab::Channel(4).label(), "Channel 4");
    assert_eq!(ChatTab::Server.label(), "Server");
    assert_eq!(ChatTab::Private(7).label(), "DM #7");

    assert_eq!(chat.recall_previous(), None);
    chat.history = vec!["one".to_owned(), "two".to_owned(), "three".to_owned()];
    assert_eq!(chat.recall_previous().as_deref(), Some("three"));
    assert_eq!(chat.composer, "three");
    assert_eq!(chat.recall_previous().as_deref(), Some("two"));
    assert_eq!(chat.recall_previous().as_deref(), Some("one"));
    assert_eq!(chat.recall_previous().as_deref(), Some("one"));
    assert_eq!(chat.recall_next().as_deref(), Some("two"));
    assert_eq!(chat.recall_next().as_deref(), Some("three"));
    assert_eq!(chat.recall_next().as_deref(), Some(""));
    assert_eq!(chat.history_index, None);
    assert!(chat.composer.is_empty());
}

#[test]
fn app_state_panel_resize_defaults_actions_and_bounds() {
    let mut state = AppState::default();
    for panel_id in [
        "channel-tree-sidebar",
        "video-stage",
        "chat-panel",
        "notifications-card",
        "audio-panel-card",
        "mumble-summary-card",
        "vdo-summary-card",
        "future-panel",
    ] {
        assert!(state.is_panel_resizable(panel_id));
        assert_eq!(state.panel_size(panel_id), DEFAULT_PANEL_SIZE);
        assert_eq!(
            panel_resize_handle_key(panel_id),
            format!("{panel_id}-resize-handle")
        );
    }
    assert!(state.panels.is_resizable("unregistered"));

    assert!(state.dispatch(UiAction::ResizePanel {
        panel_id: "future-panel".to_owned(),
        size: 333.0,
    }));
    assert_eq!(state.panel_size("future-panel"), 333.0);
    assert!(state.dispatch(UiAction::ResizePanelBy {
        panel_id: "future-panel".to_owned(),
        delta: -33.0,
    }));
    assert_eq!(state.panel_size("future-panel"), 300.0);

    state.dispatch(UiAction::ResizePanel {
        panel_id: "future-panel".to_owned(),
        size: 1.0,
    });
    assert_eq!(state.panel_size("future-panel"), MIN_PANEL_SIZE);
    state.dispatch(UiAction::ResizePanel {
        panel_id: "future-panel".to_owned(),
        size: MAX_PANEL_SIZE + 10_000.0,
    });
    assert_eq!(state.panel_size("future-panel"), MAX_PANEL_SIZE);
    state.dispatch(UiAction::ResizePanel {
        panel_id: "future-panel".to_owned(),
        size: f32::NAN,
    });
    assert_eq!(state.panel_size("future-panel"), DEFAULT_PANEL_SIZE);

    state.dispatch(UiAction::ResizePanel {
        panel_id: "future-panel".to_owned(),
        size: 310.0,
    });
    assert!(state.dispatch(UiAction::ResetPanelSize("future-panel".to_owned())));
    assert_eq!(state.panel_size("future-panel"), DEFAULT_PANEL_SIZE);

    let mut horizontal = AppState::default();
    horizontal.resize_panel("a", 200.0);
    horizontal.resize_panel("b", 420.0);
    assert_eq!(horizontal.panel_size("a"), 200.0);
    assert_eq!(horizontal.panel_size("b"), 420.0);
    assert!(horizontal.panels.reset_all());
    assert_eq!(horizontal.panel_size("a"), DEFAULT_PANEL_SIZE);
    assert_eq!(horizontal.panel_size("b"), DEFAULT_PANEL_SIZE);
    assert_eq!(PanelAxis::Width, PanelAxis::default());
    assert_ne!(PanelAxis::Width, PanelAxis::Height);
}
