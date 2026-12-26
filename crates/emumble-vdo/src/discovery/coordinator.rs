//! Channel-scoped VDO.ninja stream lifecycle coordinator.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use emumble_core::error::EmumbleError;
use emumble_core::events::{
    MumbleServerConfig, MumbleServerSnapshot, SanitizedTextMessage, VdoChannelStreamDto,
};

use super::markup::{
    DEFAULT_VDO_HOSTS, format_announcement, format_stop_announcement, parse_vdo_messages_with_hosts,
};
use super::{
    AnnouncementInput, DiscoveredChannelStream, DiscoveryOp, LifecycleAction, LocalShareConfig,
};
use crate::traits::VdoRoomId;

mod channel_switch;
mod mumble_events;
mod subscriptions;
mod transitions;

pub use subscriptions::SubscribeResolution;

/// Deterministic state machine tracking Mumble channel-scoped VDO.ninja streams.
pub struct ChannelStreamLifecycle {
    pub(super) own_session: Option<u32>,
    pub(super) active_channel_id: Option<u32>,
    pub(super) streams: BTreeMap<String, DiscoveredChannelStream>,
    pub(super) local_share: Option<LocalShareConfig>,
    pub(super) passwords: HashMap<String, String>,
    pub(super) users: HashMap<u32, MumbleUser>,
    pub(super) server_config: MumbleServerConfig,
    pub(super) allowed_hosts: Vec<String>,
}

use emumble_core::events::MumbleUser;

impl Default for ChannelStreamLifecycle {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for ChannelStreamLifecycle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChannelStreamLifecycle")
            .field("own_session", &self.own_session)
            .field("active_channel_id", &self.active_channel_id)
            .field("stream_count", &self.streams.len())
            .field("local_share", &self.local_share)
            .field("cached_password_count", &self.passwords.len())
            .finish()
    }
}

impl ChannelStreamLifecycle {
    pub fn new() -> Self {
        Self {
            own_session: None,
            active_channel_id: None,
            streams: BTreeMap::new(),
            local_share: None,
            passwords: HashMap::new(),
            users: HashMap::new(),
            server_config: MumbleServerConfig::default(),
            allowed_hosts: DEFAULT_VDO_HOSTS.iter().map(|h| (*h).to_owned()).collect(),
        }
    }

    pub fn set_allowed_hosts(&mut self, hosts: Vec<String>) {
        if !hosts.is_empty() {
            self.allowed_hosts = hosts;
        }
    }

    pub fn set_server_config(&mut self, config: MumbleServerConfig) {
        self.server_config = config;
    }

    pub fn own_session(&self) -> Option<u32> {
        self.own_session
    }

    pub fn active_channel_id(&self) -> Option<u32> {
        self.active_channel_id
    }

    pub fn local_share(&self) -> Option<&LocalShareConfig> {
        self.local_share.as_ref()
    }

    pub fn get_stream(&self, stream_id: &str) -> Option<&DiscoveredChannelStream> {
        self.streams.get(stream_id)
    }

    /// Returns all discovered streams scoped to `channel_id`, sorted by `stream_id`.
    pub fn streams_for_channel(&self, channel_id: u32) -> Vec<VdoChannelStreamDto> {
        self.streams
            .values()
            .filter(|s| s.channel_id == channel_id)
            .map(DiscoveredChannelStream::to_dto)
            .collect()
    }

    /// Returns discovered streams for the local user's active Mumble channel, if known.
    pub fn active_channel_streams(&self) -> Vec<VdoChannelStreamDto> {
        self.active_channel_id
            .map(|ch| self.streams_for_channel(ch))
            .unwrap_or_default()
    }

    /// Initializes session, server config, active channel, and user map from a server snapshot.
    pub fn apply_snapshot(&mut self, snapshot: &MumbleServerSnapshot) -> Vec<LifecycleAction> {
        self.own_session = Some(snapshot.own_session);
        self.server_config = snapshot.config.clone();
        self.users.clear();
        for user in &snapshot.users {
            self.users.insert(user.session, user.clone());
        }
        self.active_channel_id = self.users.get(&snapshot.own_session).map(|u| u.channel_id);
        Vec::new()
    }

    /// Registers an active local share and emits the channel announcement action.
    pub fn start_local_share(
        &mut self,
        share: LocalShareConfig,
    ) -> Result<Vec<LifecycleAction>, EmumbleError> {
        let input = AnnouncementInput {
            stream_id: &share.stream_id,
            room_id: share.room_id.as_ref().map(VdoRoomId::as_str),
            label: &share.label,
            quality_summary: &share.quality_summary,
            has_audio: share.has_audio,
            password_mode: &share.password_mode,
            include_password_in_invite: share.include_password_in_invite,
        };
        let body = format_announcement(&input, &self.server_config)?;
        self.insert_local_stream_entry(&share);
        let channel_id = share.channel_id;
        self.local_share = Some(share);

        Ok(vec![
            LifecycleAction::SendChannelMessage { channel_id, body },
            LifecycleAction::EmitDiscoveredChannels(vec![channel_id]),
        ])
    }

    /// Stops the active local share and announces `op=stop` to its Mumble channel.
    pub fn stop_local_share(&mut self) -> Vec<LifecycleAction> {
        let Some(share) = self.local_share.take() else {
            return Vec::new();
        };
        let mut actions = Vec::new();
        if self
            .streams
            .get(&share.stream_id)
            .is_some_and(|s| s.local_owned)
        {
            self.streams.remove(&share.stream_id);
        }
        if self.own_session.is_some()
            && let Ok(body) = format_stop_announcement(
                &share.stream_id,
                share.room_id.as_ref().map(VdoRoomId::as_str),
                &share.label,
                &self.server_config,
            )
        {
            actions.push(LifecycleAction::SendChannelMessage {
                channel_id: share.channel_id,
                body,
            });
        }
        actions.push(LifecycleAction::StopLocalShare {
            stream_id: share.stream_id,
        });
        actions.push(LifecycleAction::EmitDiscoveredChannels(vec![
            share.channel_id,
        ]));
        actions
    }

    /// Ingests a sanitized Mumble `TextMessage`, updating channel stream discovery state.
    pub fn handle_text_message(&mut self, msg: &SanitizedTextMessage) -> Vec<LifecycleAction> {
        let Some(channel_id) = self.resolve_message_channel(msg) else {
            return Vec::new();
        };
        let host_refs: Vec<&str> = self.allowed_hosts.iter().map(String::as_str).collect();
        let links = parse_vdo_messages_with_hosts(msg, &host_refs);
        if links.is_empty() {
            return Vec::new();
        }

        let mut actions = Vec::new();
        let mut changed_channels = BTreeSet::new();
        for link in links {
            match link.op {
                DiscoveryOp::Start => {
                    self.apply_start_link(msg, channel_id, link, &mut changed_channels);
                }
                DiscoveryOp::Stop => {
                    self.apply_stop_link(msg, &link.stream_id, &mut actions, &mut changed_channels);
                }
            }
        }
        if !changed_channels.is_empty() {
            actions.push(LifecycleAction::EmitDiscoveredChannels(
                changed_channels.into_iter().collect(),
            ));
        }
        actions
    }
}
