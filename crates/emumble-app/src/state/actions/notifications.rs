//! Notification center, toast dismissal, and notification history actions.

use super::{AppState, UiAction};

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::ToggleNotificationCenter => state.notification_center.toggle(),
        UiAction::CloseNotificationCenter => state.notification_center.close(),
        UiAction::DismissNotification(index) => dismiss_notification(state, index),
        UiAction::ClearNotifications => clear_notifications(state),
        UiAction::DismissToast(id) => state.notification_center.dismiss_toast(id),
        _ => unreachable!("non-notification action routed to actions::notifications"),
    }
}

fn dismiss_notification(state: &mut AppState, index: usize) -> bool {
    if index >= state.notifications.len() {
        return false;
    }
    let (level, message) = state.notifications.remove(index);
    state
        .notification_center
        .dismiss_toast_matching(level, &message);
    true
}

fn clear_notifications(state: &mut AppState) -> bool {
    let had_notifications = !state.notifications.is_empty();
    let had_toasts = state.notification_center.clear_toasts();
    state.notifications.clear();
    had_notifications || had_toasts
}
