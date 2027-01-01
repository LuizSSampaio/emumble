//! Channel tree background context menu with channel creation and ban list entry points.

use emumble_core::permissions::{BAN, MAKE_CHANNEL, has_permission};

use super::super::super::{AppState, UiAction};
use super::super::icons;
use super::{ContextMenuEntry, FloatingContextMenu};

pub(super) fn populate_menu(s: &AppState, menu: &mut FloatingContextMenu) {
    let green = super::super::super::theme::current_accent(4);
    let red = super::super::super::theme::current_accent(2);
    menu.push(ContextMenuEntry::header(
        "context-tree-name",
        "Channel Tree",
    ));
    let mask = s.channel_permissions(0);
    if has_permission(mask, MAKE_CHANNEL) {
        menu.push(ContextMenuEntry::action(
            "context-create-channel",
            "Create Channel",
            &icons::PLUS,
            green,
            UiAction::OpenChannelEditorIn(0),
        ));
    }
    if has_permission(mask, BAN) {
        menu.push(ContextMenuEntry::action(
            "context-ban-list",
            "Ban List",
            &icons::BAN,
            red,
            UiAction::OpenBanList,
        ));
    }
    if !has_permission(mask, MAKE_CHANNEL) && !has_permission(mask, BAN) {
        menu.push(ContextMenuEntry::secondary(
            "context-tree-no-admin",
            "No administration permissions.",
        ));
    }
    if !s.channels.is_empty() {
        let blue = super::super::super::theme::current_accent(0);
        menu.push(ContextMenuEntry::divider("context-tree-expand-divider"));
        menu.push(ContextMenuEntry::action(
            "context-expand-all-channels",
            "Expand All Channels",
            &icons::PLUS,
            blue,
            UiAction::SetAllChannelsExpanded(true),
        ));
        menu.push(ContextMenuEntry::action(
            "context-collapse-all-channels",
            "Collapse All Channels",
            &icons::COLLAPSE,
            blue,
            UiAction::SetAllChannelsExpanded(false),
        ));
    }
}
