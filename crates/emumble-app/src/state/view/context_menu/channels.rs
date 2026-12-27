//! Channel context menu actions with permission gating.

use super::super::super::theme;
use emumble_core::permissions::{MAKE_CHANNEL, has_permission};
use rune::El;

use super::super::super::{AppState, UiAction};
use super::super::icons;
use super::super::widgets::line;
use super::push_action;

pub(super) fn render_channel_menu(s: &AppState, channel_id: u32, children: &mut Vec<El>) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    let name = s
        .channels
        .get(&channel_id)
        .map(|ch| ch.name.clone())
        .unwrap_or_else(|| format!("channel {channel_id}"));
    children.push(line(
        "context-channel-name",
        format!("Channel: {name}"),
        false,
    ));
    push_action(
        children,
        "context-join-channel",
        "Join Channel",
        &icons::ARROW_RIGHT,
        green,
        UiAction::JoinChannel(channel_id),
    );
    push_action(
        children,
        "context-send-channel-message",
        "Send Message to Channel / Subtree",
        &icons::SEND,
        blue,
        UiAction::SwitchChatTab(super::super::super::ChatTab::Channel(channel_id)),
    );
    push_action(
        children,
        "context-channel-info",
        "Channel Info",
        &icons::INFO,
        blue,
        UiAction::ShowChannelInfo(channel_id),
    );
    let mask = s.channel_permissions(channel_id);
    if has_permission(mask, MAKE_CHANNEL) {
        push_action(
            children,
            "context-create-subchannel",
            "Create Subchannel",
            &icons::PLUS,
            green,
            UiAction::OpenChannelEditor(None),
        );
        push_action(
            children,
            "context-edit-channel",
            "Edit Channel",
            &icons::EDIT,
            blue,
            UiAction::OpenChannelEditor(Some(channel_id)),
        );
        push_action(
            children,
            "context-remove-channel",
            "Remove Channel",
            &icons::TRASH,
            red,
            UiAction::RemoveChannel(channel_id),
        );
    }
}
