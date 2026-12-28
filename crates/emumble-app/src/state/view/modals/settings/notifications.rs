//! Notification system controls for the Settings popup.

use emumble_core::AppSettingsSnapshot;
use rune::El;

use super::super::super::super::AppState;
use super::controls::{Filter, section, setting_row, toggle_control};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    section(
        "settings-notifications-section",
        "Notifications",
        notification_rows(&draft, filter),
    )
    .into_iter()
    .collect()
}

fn notification_rows(draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let mut next_enabled = draft.clone();
    next_enabled.ui.notifications_enabled = !draft.ui.notifications_enabled;
    let mut next_toast = draft.clone();
    next_toast.ui.toast_notifications = !draft.ui.toast_notifications;
    vec![
        setting_row(
            "settings-ui-notifications-enabled",
            filter,
            "Enable notifications",
            &format!(
                "Currently {}. Collect incoming notifications in the notification center.",
                if draft.ui.notifications_enabled {
                    "enabled"
                } else {
                    "disabled"
                }
            ),
            &[
                "notifications",
                "notification",
                "center",
                "bell",
                "alerts",
                "enable",
            ],
            toggle_control(
                "settings-ui-notifications-enabled-toggle",
                "Enable notifications",
                draft.ui.notifications_enabled,
                next_enabled,
            ),
        ),
        setting_row(
            "settings-ui-toast-notifications",
            filter,
            "Toast notifications",
            &format!(
                "Currently {}. Show newly arriving notifications as a toast in the corner of the screen.",
                if draft.ui.toast_notifications {
                    "enabled"
                } else {
                    "disabled"
                }
            ),
            &[
                "toast",
                "toasts",
                "notifications",
                "popup",
                "corner",
                "alerts",
                "banner",
            ],
            toggle_control(
                "settings-ui-toast-notifications-toggle",
                "Toast notifications",
                draft.ui.toast_notifications,
                next_toast,
            ),
        ),
    ]
}
