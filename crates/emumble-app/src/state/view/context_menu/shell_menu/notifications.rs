//! Context menus for notification center items, toasts, and copyable read-only values.

use rune::{El, PopupItem, PopupMenu};

use super::super::super::super::{AppState, UiAction, theme};
use super::super::super::icons;
use super::super::{ContextMenuEntry, FloatingContextMenu};

/// Extends Rune's selection menu on read-only selectable info text with a **Copy Full Value** item.
pub(in crate::state::view) fn attach_copyable_selection_menu(
    el: El,
    copy_label: impl Into<String>,
    full_text: impl Into<String>,
) -> El {
    let copy_label = copy_label.into();
    let full_text = full_text.into();
    el.selection_menu(
        move |_s: &AppState, _ctx, mut menu: PopupMenu| {
            if !menu.entries().is_empty() {
                menu = menu.separator();
            }
            menu.item(PopupItem::new("copy-full-value", copy_label.clone()))
        },
        move |_s: &mut AppState, id, _ctx, tx| {
            if id == "copy-full-value" {
                tx.copy(full_text.clone());
            }
        },
    )
}

pub(in crate::state::view::context_menu) fn populate_notification(
    s: &AppState,
    idx: usize,
    menu: &mut FloatingContextMenu,
) {
    let red = theme::current_accent(2);
    let Some((_level, message)) = s.notifications.get(idx) else {
        menu.push(ContextMenuEntry::secondary(
            "context-notification-missing",
            "Notification no longer present.",
        ));
        return;
    };
    menu.push(ContextMenuEntry::header(
        "context-notification-title",
        "Notification",
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-notification-copy",
        "Copy Notification",
        message.clone(),
    ));
    menu.push(ContextMenuEntry::action(
        "context-notification-dismiss",
        "Dismiss",
        &icons::CLOSE,
        red,
        UiAction::DismissNotification(idx),
    ));
    menu.push(ContextMenuEntry::action(
        "context-notification-clear-all",
        "Clear All",
        &icons::TRASH,
        red,
        UiAction::ClearNotifications,
    ));
}

pub(in crate::state::view::context_menu) fn populate_toast(
    s: &AppState,
    id: u64,
    menu: &mut FloatingContextMenu,
) {
    let red = theme::current_accent(2);
    let Some(toast) = s.notification_center.toasts.iter().find(|t| t.id == id) else {
        menu.push(ContextMenuEntry::secondary(
            "context-toast-missing",
            "Notification no longer present.",
        ));
        return;
    };
    menu.push(ContextMenuEntry::header(
        "context-toast-title",
        "Notification",
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-toast-copy",
        "Copy Notification",
        toast.message.clone(),
    ));
    menu.push(ContextMenuEntry::action(
        "context-toast-dismiss",
        "Dismiss",
        &icons::CLOSE,
        red,
        UiAction::DismissToast(id),
    ));
    menu.push(ContextMenuEntry::action(
        "context-toast-open-center",
        "Open Notification Center",
        &icons::BELL,
        theme::current_accent(3),
        UiAction::ToggleNotificationCenter,
    ));
}
