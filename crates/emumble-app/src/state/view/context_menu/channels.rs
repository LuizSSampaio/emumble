//! Channel context menu actions with permission gating.

use super::super::super::theme;
use emumble_core::permissions::{MAKE_CHANNEL, has_permission};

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
    let mask = s.channel_permissions(channel_id);
    if has_permission(mask, MAKE_CHANNEL) {
        menu.push(ContextMenuEntry::divider("context-channel-divider"));
        menu.push(ContextMenuEntry::action(
            "context-create-subchannel",
            "Create Subchannel",
            &icons::PLUS,
            green,
            UiAction::OpenChannelEditor(None),
        ));
        menu.push(ContextMenuEntry::action(
            "context-edit-channel",
            "Edit Channel",
            &icons::EDIT,
            blue,
            UiAction::OpenChannelEditor(Some(channel_id)),
        ));
        menu.push(ContextMenuEntry::action(
            "context-remove-channel",
            "Remove Channel",
            &icons::TRASH,
            red,
            UiAction::RemoveChannel(channel_id),
        ));
    }
}
