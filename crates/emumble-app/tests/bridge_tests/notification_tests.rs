use emumble_app::state::{
    AppState, MAX_NOTIFICATION_TOASTS, MAX_NOTIFICATIONS, NotificationCenterState,
    NotificationToast, UiAction,
};
use emumble_core::{AppEvent, NoticeLevel};

#[test]
fn notification_center_actions_open_close_dismiss_and_clear() {
    let mut state = AppState::default();
    for idx in 0..4 {
        state.push_notification(NoticeLevel::Info, format!("notice-{idx}"));
    }
    assert_eq!(state.notifications.len(), 4);
    assert_eq!(state.notification_center.toasts.len(), 4);
    assert!(!state.notification_center.open);

    assert!(state.dispatch(UiAction::ToggleNotificationCenter));
    assert!(state.notification_center.open);
    assert!(state.dispatch(UiAction::CloseNotificationCenter));
    assert!(!state.notification_center.open);
    assert!(!state.dispatch(UiAction::CloseNotificationCenter));

    assert!(state.dispatch(UiAction::DismissNotification(1)));
    assert_eq!(
        state.notifications,
        vec![
            (NoticeLevel::Info, "notice-0".to_owned()),
            (NoticeLevel::Info, "notice-2".to_owned()),
            (NoticeLevel::Info, "notice-3".to_owned()),
        ]
    );
    assert_eq!(state.notification_center.toasts.len(), 3);
    assert!(!state.dispatch(UiAction::DismissNotification(99)));

    let toast_id = state.notification_center.toasts[0].id;
    assert!(state.dispatch(UiAction::DismissToast(toast_id)));
    assert!(!state.dispatch(UiAction::DismissToast(toast_id)));
    assert_eq!(state.notification_center.toasts.len(), 2);

    assert!(state.dispatch(UiAction::ClearNotifications));
    assert!(state.notifications.is_empty());
    assert!(state.notification_center.toasts.is_empty());
    assert!(!state.dispatch(UiAction::ClearNotifications));
}

#[test]
fn toast_queue_is_bounded_and_tracks_matching_dismissals() {
    let mut center = NotificationCenterState::default();
    for idx in 0..(MAX_NOTIFICATION_TOASTS + 3) {
        center.push_toast(NoticeLevel::Info, format!("toast-{idx}"));
    }
    assert_eq!(center.toasts.len(), MAX_NOTIFICATION_TOASTS);
    assert_eq!(center.toasts.first().unwrap().message, "toast-3");
    assert_eq!(
        center.toasts.last().unwrap().message,
        format!("toast-{}", MAX_NOTIFICATION_TOASTS + 2)
    );
    assert!(
        center
            .toasts
            .iter()
            .all(|toast: &NotificationToast| toast.id > 0)
    );
    assert!(center.dismiss_toast_matching(NoticeLevel::Info, "toast-4"));
    assert!(!center.dismiss_toast_matching(NoticeLevel::Info, "missing"));
    assert!(center.clear_toasts());
    assert!(!center.clear_toasts());
}

#[test]
fn notification_settings_gate_collection_and_toasts() {
    let mut state = AppState::default();
    assert!(state.settings.ui.notifications_enabled);
    assert!(state.settings.ui.toast_notifications);

    state.settings.ui.toast_notifications = false;
    state.push_notification(NoticeLevel::Info, "silent".to_owned());
    assert_eq!(state.notifications.len(), 1);
    assert!(state.notification_center.toasts.is_empty());

    state.settings.ui.notifications_enabled = false;
    assert!(state.apply_event(AppEvent::Notification {
        level: NoticeLevel::Error,
        message: "ignored".to_owned(),
    }));
    assert_eq!(state.notifications.len(), 1);
    assert!(state.notification_center.toasts.is_empty());

    state.settings.ui.notifications_enabled = true;
    state.settings.ui.toast_notifications = true;
    state.push_notification(NoticeLevel::Warning, "shown".to_owned());
    assert_eq!(state.notifications.len(), 2);
    assert_eq!(state.notification_center.toasts.len(), 1);
    assert_eq!(state.notification_center.toasts[0].message, "shown");
}

#[test]
fn notification_history_and_toasts_stay_bounded_fifo() {
    let mut state = AppState::default();
    let total = MAX_NOTIFICATIONS + 10;
    for idx in 0..total {
        state.push_notification(NoticeLevel::Info, format!("msg-{idx}"));
    }
    assert_eq!(state.notifications.len(), MAX_NOTIFICATIONS);
    assert_eq!(state.notifications.first().unwrap().1, "msg-10");
    assert_eq!(
        state.notifications.last().unwrap().1,
        format!("msg-{}", total - 1)
    );
    assert_eq!(
        state.notification_center.toasts.len(),
        MAX_NOTIFICATION_TOASTS
    );
    assert_eq!(
        state.notification_center.toasts.last().unwrap().message,
        format!("msg-{}", total - 1)
    );
}
