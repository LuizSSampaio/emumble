//! Translates `mumble_client_protocol::Event` stream and `SuggestConfig` into `AppEvent`s.

use std::collections::BTreeMap;

use emumble_core::events::AppEvent;
use mumble_client_protocol::{Event, Handle, ServerState, proto};

use super::SessionError;
use super::mapping::{
    map_ban_entry, map_permission_denied, map_registered_user, map_text_message, map_user_stats,
};
use super::state_mirror::ServerStateMirror;

/// Synchronizes a [`ServerStateMirror`] from protocol events and emits `emumble_core::events::AppEvent`s.
#[derive(Debug, Clone, Default)]
pub struct EventTranslator {
    mirror: ServerStateMirror,
}

impl EventTranslator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_handle(handle: &Handle) -> Self {
        let mirror = handle.with_state(ServerStateMirror::from_server_state);
        Self { mirror }
    }

    pub fn mirror(&self) -> &ServerStateMirror {
        &self.mirror
    }

    pub fn mirror_mut(&mut self) -> &mut ServerStateMirror {
        &mut self.mirror
    }

    /// Drains user sessions removed since the previous call so callers can purge voice jitter state.
    pub fn drain_removed_sessions(&mut self) -> Vec<u32> {
        self.mirror.drain_removed_sessions()
    }

    /// Synchronizes from `handle.state()` after `ServerSync` and emits `AppEvent::ServerSynced`.
    pub fn sync_from_handle(&mut self, handle: &Handle) -> AppEvent {
        handle.with_state(|state| self.sync_from_server_state(state))
    }

    /// Synchronizes from an arbitrary `ServerState` and emits `AppEvent::ServerSynced`.
    pub fn sync_from_server_state(&mut self, state: &ServerState) -> AppEvent {
        self.mirror.sync_from_server_state(state);
        AppEvent::ServerSynced(self.mirror.snapshot())
    }

    /// Translates a `mumble_client_protocol::Event` while keeping the state mirror in sync.
    ///
    /// Pass `Some(handle)` on live connections so `Event::PermissionsUpdated` reads updated ACL masks
    /// from `handle.state().permissions`.
    pub fn translate_event(&mut self, event: Event, handle: Option<&Handle>) -> Vec<AppEvent> {
        let latest_perms = handle.map(|h| h.with_state(|s| s.permissions.clone()));
        self.translate_event_with_permissions(event, latest_perms.as_ref())
    }

    /// Translates a `mumble_client_protocol::Event` with an optional pre-fetched permission map.
    pub fn translate_event_with_permissions(
        &mut self,
        event: Event,
        latest_permissions: Option<&BTreeMap<u32, u32>>,
    ) -> Vec<AppEvent> {
        match event {
            Event::ChannelUpdated(ch) => {
                vec![AppEvent::ChannelUpdated(
                    self.mirror.apply_channel_updated(&ch),
                )]
            }
            Event::ChannelRemoved(ch) => {
                self.mirror.apply_channel_remove(ch.id);
                vec![AppEvent::ChannelRemoved { channel_id: ch.id }]
            }
            Event::UserUpdated(change) => {
                vec![AppEvent::UserUpdated(
                    self.mirror.apply_user_updated(&change.user),
                )]
            }
            Event::UserRemoved {
                user,
                actor,
                reason,
                ban,
            } => {
                self.mirror.apply_user_remove(user.session);
                vec![AppEvent::UserRemoved {
                    session: user.session,
                    actor,
                    reason,
                    ban,
                }]
            }
            Event::TextMessage(msg) => {
                let allow_html = self.mirror.allow_html();
                vec![AppEvent::TextMessageReceived(map_text_message(
                    &msg, allow_html,
                ))]
            }
            Event::PermissionDenied(denied) => {
                vec![AppEvent::PermissionDenied(map_permission_denied(denied))]
            }
            Event::PermissionsUpdated { channel_id, flush } => self
                .mirror
                .apply_permissions_update(channel_id, flush, latest_permissions)
                .into_iter()
                .map(|(ch, perms)| AppEvent::PermissionsUpdated {
                    channel_id: ch,
                    permissions: perms,
                })
                .collect(),
            Event::ServerConfigUpdated(info) => {
                vec![AppEvent::ServerConfigUpdated(
                    self.mirror.apply_server_info(&info),
                )]
            }
            Event::UserStats(stats) => {
                vec![AppEvent::UserStatsReceived(map_user_stats(&stats))]
            }
            Event::UserList(users) => {
                let mapped = users.iter().map(map_registered_user).collect();
                vec![AppEvent::UserListReceived(mapped)]
            }
            Event::BanList(bans) => {
                let mapped = bans.iter().map(map_ban_entry).collect();
                vec![AppEvent::BanListReceived(mapped)]
            }
            Event::CryptSetup(_)
            | Event::UdpTunnel(_)
            | Event::PluginData(_)
            | Event::Acl(_)
            | Event::UsersQueried(_)
            | Event::ContextAction(_)
            | Event::Disconnected(_) => Vec::new(),
        }
    }

    /// Applies a decoded `SuggestConfig` message and emits `AppEvent::ServerConfigUpdated`.
    pub fn translate_suggest_config(&mut self, suggest: &proto::SuggestConfig) -> Vec<AppEvent> {
        vec![AppEvent::ServerConfigUpdated(
            self.mirror.apply_suggest_config(suggest),
        )]
    }

    /// Decodes a raw `MessageType::SuggestConfig` frame payload and emits `AppEvent::ServerConfigUpdated`.
    pub fn translate_suggest_config_bytes(
        &mut self,
        payload: &[u8],
    ) -> Result<Vec<AppEvent>, SessionError> {
        let cfg = self.mirror.apply_suggest_config_bytes(payload)?;
        Ok(vec![AppEvent::ServerConfigUpdated(cfg)])
    }
}
