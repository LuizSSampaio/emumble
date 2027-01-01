//! Channel context menu actions with Mumble ACL permission gating.

use super::super::super::theme;
use emumble_core::permissions::{MAKE_CHANNEL, WRITE, has_permission};

use super::super::super::{AppState, UiAction};
use super::super::icons;
use super::{ContextMenuEntry, FloatingContextMenu};

pub(super) fn populate_menu(s: &AppState, channel_id: u32, menu: &mut FloatingContextMenu) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    let name = s
        .channels
        .get(&channel_id)
        .map(|ch| ch.name.clone())
        .unwrap_or_else(|| format!("channel {channel_id}"));
    menu.push(ContextMenuEntry::header(
        "context-channel-name",
        format!("Channel: {name}"),
    ));
    menu.push(ContextMenuEntry::action(
        "context-join-channel",
        "Join Channel",
        &icons::ARROW_RIGHT,
        green,
        UiAction::JoinChannel(channel_id),
    ));
    menu.push(ContextMenuEntry::action(
        "context-send-channel-message",
        "Send Message to Channel / Subtree",
        &icons::SEND,
        blue,
        UiAction::SwitchChatTab(super::super::super::ChatTab::Channel(channel_id)),
    ));
    menu.push(ContextMenuEntry::action(
        "context-channel-info",
        "Channel Info",
        &icons::INFO,
        blue,
        UiAction::ShowChannelInfo(channel_id),
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-copy-channel-name",
        "Copy Channel Name",
        name,
    ));
    let has_children = s
        .channels
        .values()
        .any(|ch| ch.parent_id == Some(channel_id));
    if has_children {
        let expanded = s.channel_tree.is_expanded(channel_id);
        menu.push(ContextMenuEntry::action(
            "context-toggle-channel-expand",
            if expanded {
                "Collapse Subchannels"
            } else {
                "Expand Subchannels"
            },
            if expanded {
                &icons::COLLAPSE
            } else {
                &icons::PLUS
            },
            blue,
            UiAction::ToggleChannelExpanded(channel_id),
        ));
    }
    let mask = s.channel_permissions(channel_id);
    let can_make = has_permission(mask, MAKE_CHANNEL);
    let can_write = has_permission(mask, WRITE);
    if can_make || can_write {
        menu.push(ContextMenuEntry::divider("context-channel-admin-divider"));
    }
    if can_make {
        menu.push(ContextMenuEntry::action(
            "context-create-channel",
            "Create Channel",
            &icons::PLUS,
            green,
            UiAction::OpenChannelEditorIn(channel_id),
        ));
    }
    if can_write {
        menu.push(ContextMenuEntry::action(
            "context-edit-channel",
            "Edit Channel",
            &icons::EDIT,
            blue,
            UiAction::OpenChannelEditor(Some(channel_id)),
        ));
    }
    if can_make && channel_id != 0 {
        menu.push(ContextMenuEntry::action(
            "context-remove-channel",
            "Remove Channel",
            &icons::TRASH,
            red,
            UiAction::RemoveChannel(channel_id),
        ));
    }
}
