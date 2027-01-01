//! Chat tab, composer, and interactive VDO.ninja stream card UI actions.

use emumble_core::{BackendCommand, ChatTarget, SanitizedTextMessage, VdoSubscribeArgsDto};

use super::super::models::{ChatTab, UiEffect, message_length_status, message_tab};
use super::{AppState, UiAction, chat_image};

const MAX_CHAT_HISTORY: usize = 50;

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::SwitchChatTab(tab) => state.chat.switch_tab(tab),
        UiAction::MarkChatTabRead(tab) => state.chat.unread.remove(&tab).is_some(),
        UiAction::ClearChatTab(tab) => clear_chat_tab(state, &tab),
        UiAction::QuoteChatMessage { sender, text } => quote_chat_message(state, &sender, &text),
        UiAction::CopyText(text) => {
            state.queue_effect(UiEffect::CopyText(text));
            true
        }
        UiAction::SendChat => send_chat(state),
        UiAction::SendChatImage { bytes } => chat_image::send_chat_image(state, bytes),
        UiAction::SetComposer(text) => state.chat.set_composer(text),
        UiAction::ToggleEmojiPicker => {
            state.chat.emoji_picker_open = !state.chat.emoji_picker_open;
            true
        }
        UiAction::InsertEmoji(emoji) => state.chat.insert_emoji(&emoji),
        UiAction::WatchStream {
            stream_id,
            password,
        } => watch_stream(state, stream_id, password),
        UiAction::StopWatchingStream(stream_id) => stop_watching(state, stream_id),
        UiAction::SubmitStreamPassword {
            stream_id,
            password,
        } => {
            state
                .chat
                .set_stream_password_draft(&stream_id, password.clone());
            watch_stream(state, stream_id, Some(password))
        }
        UiAction::CopyStreamLink(stream_id) => copy_stream_link(state, &stream_id),
        _ => unreachable!("non-chat action routed to actions::chat"),
    }
}

impl AppState {
    /// Routes the open chat tab to the current connected channel after channel/user changes.
    pub fn apply_chat_route(&mut self) {
        if let Some(channel_id) = self.current_channel_id() {
            self.channel_tree.active_channel = Some(channel_id);
            self.chat.switch_tab(ChatTab::Channel(channel_id));
        }
    }

    /// Returns all tabs exposed in the chat pill switcher.
    pub fn available_chat_tabs(&self) -> Vec<ChatTab> {
        let mut tabs = vec![
            ChatTab::Channel(self.current_channel_id().unwrap_or(0)),
            ChatTab::Server,
        ];
        let mut private_sessions: Vec<u32> = self
            .chat_messages
            .iter()
            .filter_map(|msg| match super::super::models::message_tab(msg) {
                ChatTab::Private(session) => Some(session),
                _ => None,
            })
            .collect();
        private_sessions.extend(self.chat.unread.keys().filter_map(|tab| match tab {
            ChatTab::Private(session) => Some(*session),
            _ => None,
        }));
        private_sessions.sort_unstable();
        private_sessions.dedup();
        tabs.extend(private_sessions.into_iter().map(ChatTab::Private));
        tabs
    }
}

fn send_chat(state: &mut AppState) -> bool {
    let text = state.chat.composer.trim().to_owned();
    if text.is_empty() {
        return false;
    }
    let max_length = state
        .server_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.config.message_length);
    let (_, too_long) = message_length_status(&text, max_length);
    if too_long {
        state.push_notification(
            emumble_core::NoticeLevel::Warning,
            format!(
                "Message exceeds server limit of {} characters.",
                max_length.unwrap_or(0)
            ),
        );
        return false;
    }
    let target = active_chat_target(state);
    let html = text_to_mumble_html(&text);
    let local_message = local_echo_message(state, target.clone(), html.clone());
    state.queue_command(BackendCommand::SendTextMessage { target, html });
    state.push_chat_message(local_message);
    if state.chat.history.len() >= MAX_CHAT_HISTORY {
        state.chat.history.remove(0);
    }
    state.chat.history.push(text);
    state.chat.history_index = None;
    state.chat.set_composer("");
    true
}

pub(super) fn active_chat_target(state: &AppState) -> ChatTarget {
    match &state.chat.active_tab {
        ChatTab::Channel(channel_id) => ChatTarget {
            channels: vec![*channel_id],
            ..ChatTarget::default()
        },
        ChatTab::Private(session) => ChatTarget {
            sessions: vec![*session],
            ..ChatTarget::default()
        },
        ChatTab::Server => ChatTarget {
            channels: state.current_channel_id().into_iter().collect(),
            ..ChatTarget::default()
        },
    }
}

pub(super) fn local_echo_message(
    state: &AppState,
    target: ChatTarget,
    html: String,
) -> SanitizedTextMessage {
    let spans = emumble_mumble::parse_sanitized_to_blocks(&html);
    SanitizedTextMessage {
        actor_session: state
            .server_snapshot
            .as_ref()
            .map(|snapshot| snapshot.own_session),
        target,
        html,
        spans,
    }
}

fn text_to_mumble_html(text: &str) -> String {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    escaped.replace('\n', "<br/>")
}

fn watch_stream(state: &mut AppState, stream_id: String, password: Option<String>) -> bool {
    if stream_id.trim().is_empty() {
        return false;
    }
    let channel_id = state
        .vdo_channel_streams
        .iter()
        .find_map(|(channel_id, streams)| {
            streams
                .iter()
                .any(|stream| stream.stream_id == stream_id)
                .then_some(*channel_id)
        })
        .or_else(|| state.current_channel_id());
    let password = password.filter(|p| !p.is_empty());
    state.chat.watched_streams.insert(stream_id.clone());
    state.chat.clear_stream_password_draft(&stream_id);
    state.vdo_password_prompt_stream = state
        .vdo_password_prompt_stream
        .take()
        .filter(|sid| sid != &stream_id);
    if state.stage.focused_stream.is_none() {
        state.stage.focused_stream = Some(stream_id.clone());
    }
    let watch_gen = state.chat.bump_watch_generation(&stream_id);
    state.queue_command(BackendCommand::SubscribeVdoStream(VdoSubscribeArgsDto {
        stream_id,
        channel_id,
        no_password: false,
        password,
        watch_gen: Some(watch_gen),
    }));
    true
}

fn stop_watching(state: &mut AppState, stream_id: String) -> bool {
    let was_watched = state.chat.watched_streams.remove(&stream_id);
    if state.stage.focused_stream.as_deref() == Some(stream_id.as_str()) {
        state.stage.focused_stream = None;
    }
    state.queue_command(BackendCommand::UnsubscribeVdoStream { stream_id });
    was_watched
}

fn clear_chat_tab(state: &mut AppState, tab: &ChatTab) -> bool {
    let before = state.chat_messages.len();
    state.chat_messages.retain(|msg| message_tab(msg) != *tab);
    let cleared_messages = state.chat_messages.len() != before;
    let cleared_unread = state.chat.unread.remove(tab).is_some();
    state.context_menu = None;
    state.channel_tree.context_menu = None;
    cleared_messages || cleared_unread
}

fn quote_chat_message(state: &mut AppState, sender: &str, text: &str) -> bool {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let snippet: String = if single_line.chars().count() > 160 {
        let mut s: String = single_line.chars().take(157).collect();
        s.push_str("...");
        s
    } else {
        single_line
    };
    let quote = if snippet.is_empty() {
        format!("> {sender}: ")
    } else {
        format!("> {sender}: {snippet} ")
    };
    let next = if state.chat.composer.is_empty() {
        quote
    } else {
        format!("{quote}{}", state.chat.composer)
    };
    state.context_menu = None;
    state.channel_tree.context_menu = None;
    state.chat.set_composer(next)
}

fn copy_stream_link(state: &mut AppState, stream_id: &str) -> bool {
    let invite = state
        .vdo_channel_streams
        .values()
        .flatten()
        .find(|stream| stream.stream_id == stream_id)
        .map(|stream| stream.invite_url.clone())
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| format!("https://vdo.ninja/?view={stream_id}"));
    state.queue_effect(UiEffect::CopyText(invite));
    true
}
