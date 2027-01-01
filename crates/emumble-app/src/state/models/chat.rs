use std::collections::{BTreeMap, BTreeSet};

use emumble_core::SanitizedTextMessage;
use rune::TextEdit;

use super::image_viewer::ChatImageViewerState;
use super::shell_fields::FieldBuffer;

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
#[derive(Clone, Default)]
pub struct ChatState {
    pub active_tab: ChatTab,
    pub unread: BTreeMap<ChatTab, usize>,
    pub composer: String,
    pub composer_edit: TextEdit,
    pub emoji_picker_open: bool,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub password_drafts: BTreeMap<String, String>,
    pub(crate) password_edits: BTreeMap<String, FieldBuffer>,
    pub watched_streams: BTreeSet<String>,
    pub(crate) watch_generations: BTreeMap<String, u64>,
    pub image_viewer: Option<ChatImageViewerState>,
}

impl std::fmt::Debug for ChatState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatState")
            .field("active_tab", &self.active_tab)
            .field("unread", &self.unread)
            .field("composer", &self.composer)
            .field("emoji_picker_open", &self.emoji_picker_open)
            .field("history", &self.history)
            .field("history_index", &self.history_index)
            .field("password_draft_count", &self.password_drafts.len())
            .field("watched_streams", &self.watched_streams)
            .field("image_viewer", &self.image_viewer)
            .finish()
    }
}

impl PartialEq for ChatState {
    fn eq(&self, other: &Self) -> bool {
        self.active_tab == other.active_tab
            && self.unread == other.unread
            && self.composer == other.composer
            && self.composer_edit == other.composer_edit
            && self.emoji_picker_open == other.emoji_picker_open
            && self.history == other.history
            && self.history_index == other.history_index
            && self.password_drafts == other.password_drafts
            && self.watched_streams == other.watched_streams
            && self.image_viewer == other.image_viewer
    }
}

impl Eq for ChatState {}

impl ChatState {
    pub(crate) fn password_edit(&self, stream_id: &str) -> &TextEdit {
        static EMPTY: std::sync::OnceLock<TextEdit> = std::sync::OnceLock::new();
        self.password_edits
            .get(stream_id)
            .map(|buf| &buf.edit)
            .unwrap_or_else(|| {
                EMPTY.get_or_init(|| {
                    let mut edit = TextEdit::new(String::new());
                    edit.set_secure(true);
                    edit
                })
            })
    }

    pub(crate) fn password_edit_mut(&mut self, stream_id: &str) -> &mut TextEdit {
        let seed = self
            .password_drafts
            .get(stream_id)
            .cloned()
            .unwrap_or_default();
        &mut self
            .password_edits
            .entry(stream_id.to_owned())
            .or_insert_with(|| FieldBuffer::secure(seed))
            .edit
    }

    pub(crate) fn sync_password_from_edit(&mut self, stream_id: &str) {
        if let Some(buf) = self.password_edits.get_mut(stream_id) {
            let draft = self
                .password_drafts
                .entry(stream_id.to_owned())
                .or_default();
            buf.sync_to(draft);
        }
    }

    pub(crate) fn set_stream_password_draft(&mut self, stream_id: &str, password: String) {
        let buf = self
            .password_edits
            .entry(stream_id.to_owned())
            .or_insert_with(|| FieldBuffer::secure(password.clone()));
        buf.sync_from(&password);
        self.password_drafts.insert(stream_id.to_owned(), password);
    }

    pub(crate) fn clear_stream_password_draft(&mut self, stream_id: &str) {
        self.password_drafts.remove(stream_id);
        self.password_edits.remove(stream_id);
    }

    pub(crate) fn bump_watch_generation(&mut self, stream_id: &str) -> u64 {
        let next = self
            .watch_generations
            .get(stream_id)
            .copied()
            .unwrap_or(0)
            .saturating_add(1);
        self.watch_generations.insert(stream_id.to_owned(), next);
        next
    }

    pub(crate) fn watch_generation(&self, stream_id: &str) -> u64 {
        self.watch_generations.get(stream_id).copied().unwrap_or(0)
    }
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
