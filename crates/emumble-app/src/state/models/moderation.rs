//! Moderation and admin dialog state for channels, users, kicks, bans, and moves.

use std::fmt;

use emumble_core::MumbleBanEntry;

use super::shell_fields::FieldBuffer;

/// Active moderation dialog state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModerationState {
    pub kick_ban: Option<KickBanDialog>,
    pub channel_editor: Option<ChannelEditorState>,
    pub move_user: Option<MoveUserDialog>,
    pub ban_list_open: bool,
    pub ban_list_draft: Vec<MumbleBanEntry>,
}

/// Kick or ban dialog with an editable reason field.
#[derive(Clone, Debug)]
pub struct KickBanDialog {
    pub session: u32,
    pub username: String,
    pub ban: bool,
    pub reason: String,
    pub duration_secs: Option<u32>,
    pub ip_mask: Option<String>,
    pub error: Option<String>,
    pub(crate) reason_buf: FieldBuffer,
}

impl KickBanDialog {
    pub fn new(session: u32, username: impl Into<String>, ban: bool) -> Self {
        let username = username.into();
        Self {
            session,
            username,
            ban,
            reason: String::new(),
            duration_secs: None,
            ip_mask: None,
            error: None,
            reason_buf: FieldBuffer::new(String::new()),
        }
    }

    pub(crate) fn sync_reason(&mut self) {
        self.reason_buf.sync_to(&mut self.reason);
    }

    pub(crate) fn collect_fields(&mut self) {
        self.reason_buf.reconcile(&mut self.reason);
    }
}

impl PartialEq for KickBanDialog {
    fn eq(&self, other: &Self) -> bool {
        self.session == other.session
            && self.username == other.username
            && self.ban == other.ban
            && self.reason == other.reason
            && self.duration_secs == other.duration_secs
            && self.ip_mask == other.ip_mask
            && self.error == other.error
    }
}

impl Eq for KickBanDialog {}

/// Create/edit channel dialog with Rune text buffers.
#[derive(Clone, Debug)]
pub struct ChannelEditorState {
    pub editing_channel: Option<u32>,
    pub parent_id: u32,
    pub name: String,
    pub description: String,
    pub temporary: bool,
    pub position: i32,
    pub max_users: Option<u32>,
    pub error: Option<String>,
    pub(crate) name_buf: FieldBuffer,
    pub(crate) description_buf: FieldBuffer,
    pub(crate) position_buf: FieldBuffer,
    pub(crate) max_users_buf: FieldBuffer,
}

impl ChannelEditorState {
    pub fn new(
        editing_channel: Option<u32>,
        parent_id: u32,
        name: String,
        description: String,
        temporary: bool,
        position: i32,
        max_users: Option<u32>,
    ) -> Self {
        let mut editor = Self {
            editing_channel,
            parent_id,
            name,
            description,
            temporary,
            position,
            max_users,
            error: None,
            name_buf: FieldBuffer::default(),
            description_buf: FieldBuffer::default(),
            position_buf: FieldBuffer::default(),
            max_users_buf: FieldBuffer::default(),
        };
        editor.sync_from_fields();
        editor
    }

    pub(crate) fn sync_from_fields(&mut self) {
        self.name_buf.sync_from(&self.name);
        self.description_buf.sync_from(&self.description);
        self.position_buf.sync_from(&format!("{}", self.position));
        let max_users = self.max_users.map(|n| n.to_string()).unwrap_or_default();
        self.max_users_buf.sync_from(&max_users);
    }

    pub(crate) fn sync_name(&mut self) {
        self.name_buf.sync_to(&mut self.name);
    }

    pub(crate) fn sync_description(&mut self) {
        self.description_buf.sync_to(&mut self.description);
    }

    pub(crate) fn sync_position(&mut self) {
        if let Ok(parsed) = self.position_buf.edit.text.trim().parse::<i32>() {
            self.position = parsed;
        }
    }

    pub(crate) fn sync_max_users(&mut self) {
        let text = self.max_users_buf.edit.text.trim();
        if text.is_empty() {
            self.max_users = None;
        } else if let Ok(parsed) = text.parse::<u32>() {
            self.max_users = (parsed > 0).then_some(parsed);
        }
    }

    pub(crate) fn collect_fields(&mut self) {
        self.name_buf.reconcile(&mut self.name);
        self.description_buf.reconcile(&mut self.description);
        let mut position = self.position.to_string();
        self.position_buf.sync_to(&mut position);
        if let Ok(parsed) = position.trim().parse::<i32>() {
            self.position = parsed;
        }
        let mut max_users = self.max_users.map(|n| n.to_string()).unwrap_or_default();
        self.max_users_buf.reconcile(&mut max_users);
        self.max_users = max_users.trim().parse::<u32>().ok().filter(|n| *n > 0);
    }

    pub(crate) fn parse_position(&self) -> Result<i32, String> {
        let text = self.position_buf.edit.text.trim();
        if text.is_empty() {
            return Ok(0);
        }
        text.parse::<i32>()
            .map_err(|_| "position must be a whole number".to_owned())
    }

    pub(crate) fn parse_max_users(&self) -> Result<Option<u32>, String> {
        let text = self.max_users_buf.edit.text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let parsed = text
            .parse::<u32>()
            .map_err(|_| "max users must be a whole number".to_owned())?;
        Ok((parsed > 0).then_some(parsed))
    }
}

impl PartialEq for ChannelEditorState {
    fn eq(&self, other: &Self) -> bool {
        self.editing_channel == other.editing_channel
            && self.parent_id == other.parent_id
            && self.name == other.name
            && self.description == other.description
            && self.temporary == other.temporary
            && self.position == other.position
            && self.max_users == other.max_users
            && self.error == other.error
    }
}

impl Eq for ChannelEditorState {}

/// Channel picker dialog for moving a user to another channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveUserDialog {
    pub session: u32,
    pub username: String,
    pub current_channel: u32,
}

impl fmt::Display for MoveUserDialog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (session {})", self.username, self.session)
    }
}
