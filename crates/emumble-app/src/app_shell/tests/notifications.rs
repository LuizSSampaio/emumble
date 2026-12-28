//! Headless UI tests for the bottom-bar notification center, toasts, and settings.

use emumble_app::state::{AppState, UiAction};
use emumble_core::{AppEvent, BackendCommand, NoticeLevel};
use rune::{ElementInfo, Runtime};

use super::helpers::{
    click_key, click_settings_key, element_keys, open_settings, scroll_settings, shell_runtime,
};

fn element(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn push(state: &mut AppState, level: NoticeLevel, message: &str) {
    state.push_notification(level, message.to_owned());
}

fn sync(rt: &mut Runtime<AppState>) {
    rt.frame(0.016);
    rt.settle_all();
    rt.frame(0.0);
}

#[test]
fn notification_panel_and_bottom_bar_message_are_removed_and_bell_button_added() {
    let mut state = AppState::default();
    push(&mut state, NoticeLevel::Warning, "old notice");
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    let keys = element_keys(&rt);
    for removed in [
        "notifications-card",
        "notifications-list",
        "status-latest-notice",
        "status-notice-icon",
    ] {
        assert!(!keys.contains(removed), "{removed} must be removed");
    }
    assert!(keys.contains("notification-center-button"));
    let button = element(&rt, "notification-center-button");
    assert_eq!(button.role, "button");
    assert_eq!(button.label.as_deref(), Some("Notifications"));
    let bell = element(&rt, "notification-center-icon");
    assert_eq!(bell.role, "icon");
    assert!(bell.rect[2] > 0.0 && bell.rect[3] > 0.0);
}

#[test]
fn bell_opens_center_with_all_notifications_and_supports_individual_and_clear_dismiss() {
    let mut state = AppState::default();
    for idx in 0..12 {
        push(&mut state, NoticeLevel::Info, &format!("message-{idx}"));
    }
    push(&mut state, NoticeLevel::Error, "latest alert");
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    assert!(!element_keys(&rt).contains("notification-center-panel"));

    click_key(&mut rt, "notification-center-button");
    assert!(rt.state.notification_center.open);
    let keys = element_keys(&rt);
    for expected in [
        "notification-center-panel",
        "notification-center-header",
        "notification-center-title",
        "notification-center-count",
        "notification-center-list",
        "notification-center-clear",
        "notification-center-close",
    ] {
        assert!(keys.contains(expected), "missing {expected}");
    }
    for idx in 0..13 {
        let key = format!("notification-center-item-{idx}");
        assert!(keys.contains(&key), "missing {key}");
        assert!(keys.contains(&format!("notification-center-dismiss-{idx}")));
    }
    assert_eq!(
        element(&rt, "notification-center-message-12")
            .text
            .as_deref(),
        Some("latest alert")
    );
    assert_eq!(
        element(&rt, "notification-center-count").text.as_deref(),
        Some("13")
    );

    click_key(&mut rt, "notification-center-dismiss-12");
    sync(&mut rt);
    assert_eq!(rt.state.notifications.len(), 12);
    assert_eq!(rt.state.notifications.last().unwrap().1, "message-11");
    assert!(
        !rt.state
            .notification_center
            .toasts
            .iter()
            .any(|toast| toast.message == "latest alert")
    );
    assert!(!element_keys(&rt).contains("notification-center-item-12"));

    click_key(&mut rt, "notification-center-clear");
    sync(&mut rt);
    assert!(rt.state.notifications.is_empty());
    assert!(rt.state.notification_center.toasts.is_empty());
    let keys = element_keys(&rt);
    assert!(keys.contains("notification-center-empty"));
    assert!(!keys.contains("notification-center-item-0"));
    assert!(!keys.contains("notification-center-clear"));

    click_key(&mut rt, "notification-center-close");
    sync(&mut rt);
    assert!(!rt.state.notification_center.open);
    assert!(!element_keys(&rt).contains("notification-center-panel"));

    click_key(&mut rt, "notification-center-button");
    click_key(&mut rt, "notification-center-button");
    sync(&mut rt);
    assert!(!rt.state.notification_center.open);
}

#[test]
fn arriving_notification_shows_corner_toast_that_dismisses_independently() {
    let mut rt = shell_runtime(AppState::default());
    rt.frame(0.0);
    assert!(!element_keys(&rt).contains("notification-toast-stack"));
    rt.update(|state, _| {
        assert!(state.apply_event(AppEvent::Notification {
            level: NoticeLevel::Warning,
            message: "New warning".to_owned(),
        }));
    });
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("notification-toast-stack"));
    assert!(keys.contains("notification-toast-1"));
    assert_eq!(
        element(&rt, "notification-toast-message-1").text.as_deref(),
        Some("New warning")
    );
    let stack = element(&rt, "notification-toast-stack").rect;
    let [x, y, w, _] = stack;
    assert!(w > 200.0, "toast stack width {w}");
    assert!(
        x + w > 1000.0,
        "toast should sit in the right corner: {stack:?}"
    );
    assert!(y < 100.0, "toast should sit near the top corner: {stack:?}");

    click_key(&mut rt, "notification-toast-1-dismiss");
    sync(&mut rt);
    assert!(rt.state.notification_center.toasts.is_empty());
    assert_eq!(rt.state.notifications.len(), 1);
    let keys = element_keys(&rt);
    assert!(!keys.contains("notification-toast-stack"));
    assert!(!keys.contains("notification-toast-1"));
}

#[test]
fn notification_settings_control_toasts_and_notification_collection() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    click_key(&mut rt, "settings-tab-notifications");
    scroll_settings(&mut rt, -4_000.0);
    let keys = element_keys(&rt);
    for expected in [
        "settings-notifications-section",
        "settings-ui-notifications-enabled",
        "settings-ui-notifications-enabled-toggle",
        "settings-ui-toast-notifications",
        "settings-ui-toast-notifications-toggle",
    ] {
        assert!(keys.contains(expected), "missing {expected}");
    }

    click_settings_key(&mut rt, "settings-ui-toast-notifications-toggle");
    assert!(!rt.state.settings_panel.draft.ui.toast_notifications);
    click_key(&mut rt, "settings-save-button");
    assert!(!rt.state.settings.ui.toast_notifications);
    assert!(rt.state.settings.ui.notifications_enabled);
    let commands = rt.state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::ApplySettings(snapshot)
            if !snapshot.ui.toast_notifications && snapshot.ui.notifications_enabled
    )));

    rt.update(|state, _| {
        assert!(state.apply_event(AppEvent::Notification {
            level: NoticeLevel::Info,
            message: "collected only".to_owned(),
        }));
    });
    sync(&mut rt);
    assert_eq!(rt.state.notifications.len(), 2);
    assert_eq!(rt.state.notifications.last().unwrap().1, "collected only");
    assert!(rt.state.notification_center.toasts.is_empty());
    assert!(!element_keys(&rt).contains("notification-toast-stack"));

    scroll_settings(&mut rt, -4_000.0);
    click_settings_key(&mut rt, "settings-ui-notifications-enabled-toggle");
    assert!(!rt.state.settings_panel.draft.ui.notifications_enabled);
    click_key(&mut rt, "settings-save-button");
    assert!(!rt.state.settings.ui.notifications_enabled);
    let commands = rt.state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::ApplySettings(snapshot) if !snapshot.ui.notifications_enabled
    )));

    rt.update(|state, _| {
        assert!(state.apply_event(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: "should be ignored".to_owned(),
        }));
    });
    sync(&mut rt);
    assert_eq!(rt.state.notifications.len(), 2);
    assert_eq!(rt.state.notifications.last().unwrap().1, "collected only");
    assert!(rt.state.notification_center.toasts.is_empty());

    rt.update(|state, _| {
        state.dispatch(UiAction::UpdateSettingsDraft(Box::new(
            state.settings.clone(),
        )));
    });
}
