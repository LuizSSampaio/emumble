use std::collections::{BTreeMap, BTreeSet};

use emumble_core::SanitizedTextMessage;
use rune::TextEdit;

use super::image_viewer::ChatImageViewerState;

/// Chat tab identity: a channel conversation, the server log, or a private DM.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ChatTab {
    Channel(u32),
    Server,
    Private(u32),
}

impl Default for ChatTab {
    fn default() -> Self {
        Self::Channel(0)
    }
}

impl ChatTab {
    pub fn label(&self) -> String {
        match self {
            Self::Channel(id) => format!("Channel {id}"),
            Self::Server => "Server".to_owned(),
            Self::Private(session) => format!("DM #{session}"),
        }
    }
}

/// Chat tabs, unread badges, composer draft/history, and stream card inputs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatState {
    pub active_tab: ChatTab,
    pub unread: BTreeMap<ChatTab, usize>,
    pub composer: String,
    pub composer_edit: TextEdit,
    pub emoji_picker_open: bool,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub password_drafts: BTreeMap<String, String>,
    pub watched_streams: BTreeSet<String>,
    pub image_viewer: Option<ChatImageViewerState>,
}

impl Eq for ChatState {}

impl ChatState {
    /// Editable Rune text model backing the chat composer input.
    pub fn composer_edit(&self) -> &TextEdit {
        &self.composer_edit
    }

    pub fn composer_edit_mut(&mut self) -> &mut TextEdit {
        &mut self.composer_edit
    }

    /// Replaces the composer draft and its Rune edit buffer together.
    pub fn set_composer(&mut self, value: impl Into<String>) -> bool {
        let value = value.into();
        if self.composer == value && self.composer_edit.text == value {
            return false;
        }
        self.composer = value.clone();
        self.composer_edit.replace_text(value);
        true
    }

    /// Appends a Unicode emoji to the composer draft.
    pub fn insert_emoji(&mut self, emoji: &str) -> bool {
        if emoji.is_empty() {
            return false;
        }
        self.set_composer(format!("{}{emoji}", self.composer))
    }

    /// Copies edits from the Rune text model back into the plain composer draft string.
    pub fn sync_composer_from_edit(&mut self) -> bool {
        if self.composer == self.composer_edit.text {
            return false;
        }
        self.composer = self.composer_edit.text.clone();
        true
    }

    /// Marks messages for `tab` as read by clearing its unread counter.
    pub fn mark_read(&mut self, tab: &ChatTab) {
        self.unread.remove(tab);
    }

    pub fn unread_for(&self, tab: &ChatTab) -> usize {
        self.unread.get(tab).copied().unwrap_or(0)
    }

    pub fn unread_total(&self) -> usize {
        self.unread.values().sum()
    }

    pub fn record_incoming(&mut self, tab: &ChatTab) -> bool {
        if &self.active_tab == tab {
            return false;
        }
        *self.unread.entry(tab.clone()).or_insert(0) += 1;
        true
    }

    pub fn switch_tab(&mut self, tab: ChatTab) -> bool {
        if self.active_tab == tab {
            return false;
        }
        self.active_tab = tab.clone();
        self.unread.remove(&tab);
        true
    }

    pub fn recall_previous(&mut self) -> Option<String> {
        if self.history.is_empty() {
            return None;
        }
        let next = match self.history_index {
            None => self.history.len() - 1,
            Some(0) => 0,
            Some(idx) => idx - 1,
        };
        self.history_index = Some(next);
        let recalled = self.history[next].clone();
        self.set_composer(recalled.clone());
        Some(recalled)
    }

    pub fn recall_next(&mut self) -> Option<String> {
        let idx = self.history_index?;
        if idx + 1 >= self.history.len() {
            self.history_index = None;
            self.composer.clear();
            return Some(String::new());
        }
        let next = idx + 1;
        self.history_index = Some(next);
        let recalled = self.history[next].clone();
        self.set_composer(recalled.clone());
        Some(recalled)
    }
}

/// Filters retained chat messages to those routed to `tab`.
pub fn messages_for_tab<'a>(
    messages: impl IntoIterator<Item = &'a SanitizedTextMessage>,
    tab: &ChatTab,
) -> Vec<&'a SanitizedTextMessage> {
    messages
        .into_iter()
        .filter(|msg| message_tab(msg) == *tab)
        .collect()
}

/// Classifies a private DM, a channel message, or a server-scope message.
pub fn message_tab(msg: &SanitizedTextMessage) -> ChatTab {
    if let Some(session) = msg.target.sessions.first() {
        return ChatTab::Private(*session);
    }
    if let Some(channel) = msg.target.channels.first() {
        return ChatTab::Channel(*channel);
    }
    if let Some(channel) = msg.target.trees.first() {
        return ChatTab::Channel(*channel);
    }
    ChatTab::Server
}

/// Characters remaining before the server-configured message length limit is exceeded.
pub fn message_length_status(text: &str, max_length: Option<u32>) -> (usize, bool) {
    let used = text.chars().count();
    match max_length.filter(|&limit| limit > 0) {
        Some(limit) => (used, used > limit as usize),
        None => (used, false),
    }
}
