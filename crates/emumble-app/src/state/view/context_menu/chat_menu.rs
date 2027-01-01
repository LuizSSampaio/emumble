//! Context menus for chat tabs, message list, messages, and stream cards.

use super::super::super::models::messages_for_tab;
use super::super::super::{AppState, ChatTab, UiAction, theme};
use super::super::icons;
use super::{ContextMenuEntry, FloatingContextMenu};

mod attachments;

pub(in crate::state::view) use attachments::{
    attach_inline_image_menu, attach_link_selection_menu, attach_message_selection_menu,
    message_plain_text,
};

pub(super) fn populate_tab(s: &AppState, tab: &ChatTab, menu: &mut FloatingContextMenu) {
    let blue = theme::current_accent(0);
    let red = theme::current_accent(2);
    let label = tab.label();
    menu.push(ContextMenuEntry::header(
        "context-chat-tab-name",
        label.clone(),
    ));
    menu.push(ContextMenuEntry::action(
        "context-chat-tab-switch",
        "Switch to Tab",
        &icons::CHAT,
        blue,
        UiAction::SwitchChatTab(tab.clone()),
    ));
    if s.chat.unread_for(tab) > 0 {
        menu.push(ContextMenuEntry::action(
            "context-chat-tab-read",
            "Mark as Read",
            &icons::CHECK,
            theme::current_accent(4),
            UiAction::MarkChatTabRead(tab.clone()),
        ));
    }
    menu.push(ContextMenuEntry::copy_text(
        "context-chat-tab-copy",
        "Copy Tab Name",
        label,
    ));
    menu.push(ContextMenuEntry::divider("context-chat-tab-divider"));
    menu.push(ContextMenuEntry::action(
        "context-chat-tab-clear",
        "Clear Messages",
        &icons::TRASH,
        red,
        UiAction::ClearChatTab(tab.clone()),
    ));
}

pub(super) fn populate_area(s: &AppState, menu: &mut FloatingContextMenu) {
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    let tab = s.chat.active_tab.clone();
    let scoped = messages_for_tab(s.chat_messages.iter(), &tab);
    menu.push(ContextMenuEntry::header(
        "context-chat-area-title",
        format!("Chat: {}", tab.label()),
    ));
    if !scoped.is_empty() {
        let all_text = scoped
            .iter()
            .map(|msg| message_plain_text(msg))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if !all_text.is_empty() {
            menu.push(ContextMenuEntry::copy_text(
                "context-chat-copy-all",
                "Copy All Messages",
                all_text,
            ));
        }
    }
    menu.push(ContextMenuEntry::action_tx(
        "context-chat-paste-composer",
        "Paste into Message",
        &icons::PASTE,
        green,
        |_s, tx| {
            tx.focus("chat-composer-text", false);
            tx.request_paste();
        },
    ));
    if !scoped.is_empty() {
        menu.push(ContextMenuEntry::divider("context-chat-area-divider"));
        menu.push(ContextMenuEntry::action(
            "context-chat-clear-tab",
            "Clear Messages",
            &icons::TRASH,
            red,
            UiAction::ClearChatTab(tab),
        ));
    } else {
        menu.push(ContextMenuEntry::secondary(
            "context-chat-area-empty",
            "No messages yet.",
        ));
    }
}

pub(super) fn populate_message(s: &AppState, idx: usize, menu: &mut FloatingContextMenu) {
    let tab = s.chat.active_tab.clone();
    let scoped = messages_for_tab(s.chat_messages.iter(), &tab);
    let Some(msg) = scoped.get(idx).copied() else {
        menu.push(ContextMenuEntry::secondary(
            "context-chat-message-missing",
            "Message no longer present.",
        ));
        return;
    };
    let own = s.server_snapshot.as_ref().map(|snap| snap.own_session);
    let sender = match msg.actor_session {
        Some(session) => s
            .users
            .get(&session)
            .map(|u| u.name.clone())
            .unwrap_or_else(|| {
                if Some(session) == own {
                    "You".to_owned()
                } else {
                    "Server".to_owned()
                }
            }),
        None => "Server".to_owned(),
    };
    let plain = message_plain_text(msg);
    let blue = theme::current_accent(0);
    menu.push(ContextMenuEntry::header(
        "context-chat-message-title",
        sender.clone(),
    ));
    if !plain.is_empty() {
        menu.push(ContextMenuEntry::copy_text(
            "context-chat-copy-message",
            "Copy Message",
            plain.clone(),
        ));
        menu.push(ContextMenuEntry::action(
            "context-chat-quote-message",
            "Quote in Chat",
            &icons::QUOTE,
            blue,
            UiAction::QuoteChatMessage {
                sender: sender.clone(),
                text: plain,
            },
        ));
    }
    menu.push(ContextMenuEntry::copy_text(
        "context-chat-copy-sender",
        "Copy Username",
        sender,
    ));
    if let Some(session) = msg.actor_session {
        menu.push(ContextMenuEntry::action(
            "context-chat-dm-sender",
            "Send Private Message",
            &icons::CHAT,
            blue,
            UiAction::OpenPrivateChat(session),
        ));
    }
    menu.push(ContextMenuEntry::divider("context-chat-message-divider"));
    populate_area(s, menu);
}

pub(super) fn populate_stream_card(s: &AppState, stream_id: &str, menu: &mut FloatingContextMenu) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    let stream = s
        .vdo_channel_streams
        .values()
        .flatten()
        .find(|st| st.stream_id == stream_id);
    let local_owned = stream.is_some_and(|st| st.local_owned);
    let watched = s.chat.watched_streams.contains(stream_id);
    let invite = stream
        .map(|st| st.invite_url.clone())
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| format!("https://vdo.ninja/?view={stream_id}"));
    menu.push(ContextMenuEntry::header(
        "context-stream-card-title",
        stream.map_or_else(|| format!("Stream {stream_id}"), |st| st.label.clone()),
    ));
    if local_owned {
        menu.push(ContextMenuEntry::action(
            "context-stream-stop-share",
            "Stop Sharing",
            &icons::CLOSE,
            red,
            UiAction::StopSharing,
        ));
    } else if watched {
        menu.push(ContextMenuEntry::action(
            "context-stream-stop-watch",
            "Stop Watching",
            &icons::CLOSE,
            red,
            UiAction::StopWatchingStream(stream_id.to_owned()),
        ));
    } else {
        menu.push(ContextMenuEntry::action(
            "context-stream-watch",
            "Watch Stream",
            &icons::EYE,
            green,
            UiAction::WatchStream {
                stream_id: stream_id.to_owned(),
                password: None,
            },
        ));
    }
    if watched || local_owned {
        menu.push(ContextMenuEntry::action(
            "context-stream-focus",
            "Focus on Stage",
            &icons::FOCUS,
            blue,
            UiAction::FocusStream(stream_id.to_owned()),
        ));
    }
    menu.push(ContextMenuEntry::copy_text(
        "context-stream-copy-link",
        "Copy Browser Link",
        invite,
    ));
}
