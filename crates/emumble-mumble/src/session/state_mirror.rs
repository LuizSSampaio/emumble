//! Authoritative mirror of Mumble server state with HTML sanitization and `ServerSync` precedence.

use std::collections::BTreeMap;

use emumble_core::events::{MumbleChannel, MumbleServerConfig, MumbleServerSnapshot, MumbleUser};
use mumble_client_protocol::version::MumbleVersion;
use mumble_client_protocol::{Channel, ServerInfo, ServerState, User, proto};

use super::SessionError;
use super::mapping::{map_channel, map_server_config, map_user};
use super::packet_tap::decode_suggest_config;

/// Authoritative mirror of `mumble_client_protocol::ServerState` + `SuggestConfig` metadata.
#[derive(Debug, Clone, Default)]
pub struct ServerStateMirror {
    state: ServerState,
    sync_welcome_text: Option<String>,
    suggest_version: Option<u32>,
    suggest_positional: Option<bool>,
    suggest_push_to_talk: Option<bool>,
    removed_sessions: Vec<u32>,
}

impl ServerStateMirror {
    pub fn new() -> Self {
        Self::default()
    }

    /// Seeds the mirror from a post-`ServerSync` `mumble_client_protocol::ServerState`.
    pub fn from_server_state(state: &ServerState) -> Self {
        let mut mirror = Self::new();
        mirror.sync_from_server_state(state);
        mirror
    }

    /// Replaces the mirrored protocol state from `ServerState` while preserving `SuggestConfig`.
    pub fn sync_from_server_state(&mut self, state: &ServerState) {
        self.state = state.clone();
        if let Some(welcome) = state.server.welcome_text.as_ref() {
            self.sync_welcome_text = Some(welcome.clone());
        }
    }

    /// Applies `ServerSync`: seeds `own_session`, `max_bandwidth`, `welcome_text_html`, and root `0` permissions.
    pub fn apply_server_sync(&mut self, msg: &proto::ServerSync) {
        if let Some(session) = msg.session {
            self.state.session = Some(session);
        }
        if msg.max_bandwidth.is_some() {
            self.state.server.max_bandwidth = msg.max_bandwidth;
        }
        if let Some(welcome) = msg.welcome_text.as_ref() {
            self.sync_welcome_text = Some(welcome.clone());
            self.state.server.welcome_text = Some(welcome.clone());
        }
        if let Some(perms) = msg.permissions {
            self.state.permissions.insert(0, perms as u32);
        }
    }

    /// Applies `ServerConfig` without clobbering `ServerSync.welcome_text_html`.
    pub fn apply_server_config(&mut self, msg: proto::ServerConfig) -> MumbleServerConfig {
        let s = &mut self.state.server;
        if msg.max_bandwidth.is_some() {
            s.max_bandwidth = msg.max_bandwidth;
        }
        if msg.allow_html.is_some() {
            s.allow_html = msg.allow_html;
        }
        if msg.message_length.is_some() {
            s.message_length = msg.message_length;
        }
        if msg.image_message_length.is_some() {
            s.image_message_length = msg.image_message_length;
        }
        if msg.max_users.is_some() {
            s.max_users = msg.max_users;
        }
        if msg.recording_allowed.is_some() {
            s.recording_allowed = msg.recording_allowed;
        }
        if self.sync_welcome_text.is_none() && msg.welcome_text.is_some() {
            s.welcome_text = msg.welcome_text;
        }
        self.config()
    }

    /// Applies `mumble_client_protocol::ServerInfo` from `Event::ServerConfigUpdated` without
    /// clobbering `ServerSync.welcome_text_html`.
    pub fn apply_server_info(&mut self, info: &ServerInfo) -> MumbleServerConfig {
        let preserved_welcome = self
            .sync_welcome_text
            .clone()
            .or_else(|| info.welcome_text.clone());
        self.state.server = info.clone();
        self.state.server.welcome_text = preserved_welcome;
        self.config()
    }

    /// Applies a `SuggestConfig` message to the mirrored config.
    pub fn apply_suggest_config(&mut self, msg: &proto::SuggestConfig) -> MumbleServerConfig {
        if let Some(v) = msg
            .version_v1
            .filter(|&v| v != 0)
            .or_else(|| MumbleVersion::from_wire(None, msg.version_v2).map(MumbleVersion::to_v1))
        {
            self.suggest_version = Some(v);
        }
        if msg.positional.is_some() {
            self.suggest_positional = msg.positional;
        }
        if msg.push_to_talk.is_some() {
            self.suggest_push_to_talk = msg.push_to_talk;
        }
        self.config()
    }

    /// Decodes and applies raw `MessageType::SuggestConfig` payload bytes.
    pub fn apply_suggest_config_bytes(
        &mut self,
        payload: &[u8],
    ) -> Result<MumbleServerConfig, SessionError> {
        let msg = decode_suggest_config(payload)?;
        Ok(self.apply_suggest_config(&msg))
    }

    pub fn apply_channel_state(&mut self, msg: proto::ChannelState) -> Option<MumbleChannel> {
        let allow_html = self.allow_html();
        self.state
            .apply_channel_state(msg)
            .map(|ch| map_channel(ch, allow_html))
    }

    pub fn apply_channel_updated(&mut self, ch: &Channel) -> MumbleChannel {
        self.state.channels.insert(ch.id, ch.clone());
        map_channel(ch, self.allow_html())
    }

    /// Removes a channel, cleans links/listeners, and purges cached permissions for `channel_id`.
    pub fn apply_channel_remove(&mut self, channel_id: u32) -> bool {
        let existed = self.state.apply_channel_remove(channel_id).is_some();
        self.state.permissions.remove(&channel_id);
        existed
    }

    pub fn apply_user_state(&mut self, msg: proto::UserState) -> Option<MumbleUser> {
        let allow_html = self.allow_html();
        self.state
            .apply_user_state(msg)
            .map(|change| map_user(&change.user, allow_html))
    }

    pub fn apply_user_updated(&mut self, user: &User) -> MumbleUser {
        self.state.users.insert(user.session, user.clone());
        map_user(user, self.allow_html())
    }

    /// Removes a user session and queues `session` for caller-side voice jitter cleanup.
    pub fn apply_user_remove(&mut self, session: u32) -> Option<MumbleUser> {
        let allow_html = self.allow_html();
        let removed = self
            .state
            .apply_user_remove(session)
            .map(|u| map_user(&u, allow_html));
        if !self.removed_sessions.contains(&session) {
            self.removed_sessions.push(session);
        }
        removed
    }

    /// Drains user sessions removed since the last drain so callers can purge voice jitter state.
    pub fn drain_removed_sessions(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.removed_sessions)
    }

    pub fn apply_permission_query(&mut self, msg: &proto::PermissionQuery) {
        if msg.flush == Some(true) {
            self.state.permissions.clear();
        }
        if let (Some(ch), Some(perms)) = (msg.channel_id, msg.permissions) {
            self.state.permissions.insert(ch, perms);
        }
    }

    /// Applies an `Event::PermissionsUpdated`, returning `(channel_id, permissions)` pairs updated.
    pub fn apply_permissions_update(
        &mut self,
        channel_id: Option<u32>,
        flush: bool,
        latest_permissions: Option<&BTreeMap<u32, u32>>,
    ) -> Vec<(u32, u32)> {
        if flush {
            self.state.permissions.clear();
            if let Some(latest) = latest_permissions {
                self.state.permissions = latest.clone();
            }
        }
        if let Some(ch) = channel_id {
            let perms = latest_permissions
                .and_then(|m| m.get(&ch).copied())
                .or_else(|| self.state.permissions.get(&ch).copied())
                .unwrap_or(0);
            self.state.permissions.insert(ch, perms);
            return vec![(ch, perms)];
        }
        if flush {
            return self
                .state
                .permissions
                .iter()
                .map(|(&ch, &perms)| (ch, perms))
                .collect();
        }
        Vec::new()
    }

    pub fn allow_html(&self) -> bool {
        self.state.server.allow_html.unwrap_or(false)
    }

    pub fn message_length(&self) -> Option<u32> {
        self.state.server.message_length
    }

    pub fn own_session(&self) -> Option<u32> {
        self.state.session
    }

    pub fn permissions_for(&self, channel_id: u32) -> Option<u32> {
        self.state.permissions.get(&channel_id).copied()
    }

    pub fn raw_state(&self) -> &ServerState {
        &self.state
    }

    pub fn config(&self) -> MumbleServerConfig {
        let raw_welcome =
            self.sync_welcome_text
                .as_deref()
                .or(self.state.server.welcome_text.as_deref());
        map_server_config(
            &self.state.server,
            raw_welcome,
            self.suggest_version,
            self.suggest_positional,
            self.suggest_push_to_talk,
        )
    }

    pub fn snapshot(&self) -> MumbleServerSnapshot {
        let allow_html = self.allow_html();
        MumbleServerSnapshot {
            own_session: self.state.session.unwrap_or(0),
            config: self.config(),
            channels: self
                .state
                .channels
                .values()
                .map(|ch| map_channel(ch, allow_html))
                .collect(),
            users: self
                .state
                .users
                .values()
                .map(|u| map_user(u, allow_html))
                .collect(),
            permissions: self
                .state
                .permissions
                .iter()
                .map(|(&ch, &perm)| (ch, perm))
                .collect(),
        }
    }
}
