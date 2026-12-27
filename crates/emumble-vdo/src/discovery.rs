//! Murmur-safe `TextMessage` discovery markup, parsing, and channel stream lifecycle.

use std::fmt;

use emumble_core::events::{VdoChannelStreamDto, VdoChannelSwitchPolicy};

use crate::protocol::sanitize::PasswordMode;
use crate::traits::VdoRoomId;

pub mod coordinator;
pub mod markup;

#[cfg(test)]
mod tests;

pub use coordinator::ChannelStreamLifecycle;
pub use markup::{
    DEFAULT_VDO_HOSTS, format_announcement, format_stop_announcement, parse_vdo_messages,
    parse_vdo_messages_with_hosts, parse_vdo_url,
};

/// Operation encoded in a structured `#emumble=v1` VDO.ninja announcement fragment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiscoveryOp {
    Start,
    Stop,
}

/// Parameters for formatting an outbound Murmur-safe VDO.ninja channel announcement.
#[derive(Clone)]
pub struct AnnouncementInput<'a> {
    pub stream_id: &'a str,
    pub room_id: Option<&'a str>,
    pub label: &'a str,
    pub quality_summary: &'a str,
    pub has_audio: bool,
    pub password_mode: &'a PasswordMode,
    pub include_password_in_invite: bool,
}

impl fmt::Debug for AnnouncementInput<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnnouncementInput")
            .field("stream_id", &self.stream_id)
            .field("room_id", &self.room_id)
            .field("label", &self.label)
            .field("quality_summary", &self.quality_summary)
            .field("has_audio", &self.has_audio)
            .field("password_mode", &self.password_mode)
            .field(
                "include_password_in_invite",
                &self.include_password_in_invite,
            )
            .finish()
    }
}

/// Inbound VDO.ninja stream link parsed from a Mumble `TextMessage`.
#[derive(Clone, PartialEq, Eq)]
pub struct ParsedVdoLink {
    pub op: DiscoveryOp,
    pub stream_id: String,
    pub room_id: Option<VdoRoomId>,
    pub label: String,
    pub quality_summary: String,
    pub has_audio: bool,
    pub password_protected: bool,
    pub unlocked: bool,
    pub password_mode: Option<PasswordMode>,
    pub invite_url: String,
}

impl fmt::Debug for ParsedVdoLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParsedVdoLink")
            .field("op", &self.op)
            .field("stream_id", &self.stream_id)
            .field("room_id", &self.room_id)
            .field("label", &self.label)
            .field("quality_summary", &self.quality_summary)
            .field("has_audio", &self.has_audio)
            .field("password_protected", &self.password_protected)
            .field("unlocked", &self.unlocked)
            .field("password_mode", &self.password_mode)
            .field("invite_url", &"[URL]")
            .finish()
    }
}

/// Channel-scoped VDO.ninja stream state tracked by [`ChannelStreamLifecycle`].
#[derive(Clone, PartialEq, Eq)]
pub struct DiscoveredChannelStream {
    pub stream_id: String,
    pub room_id: Option<VdoRoomId>,
    pub channel_id: u32,
    pub publisher_session: Option<u32>,
    pub publisher_name: Option<String>,
    pub label: String,
    pub quality_summary: String,
    pub has_audio: bool,
    pub password_protected: bool,
    pub unlocked: bool,
    pub password_mode: Option<PasswordMode>,
    pub subscribed: bool,
    pub local_owned: bool,
    pub invite_url: String,
    pub audio_gain_millis: u16,
    pub audio_muted: bool,
}

impl DiscoveredChannelStream {
    /// Converts internal stream state to the UI-facing [`VdoChannelStreamDto`].
    pub fn to_dto(&self) -> VdoChannelStreamDto {
        VdoChannelStreamDto {
            stream_id: self.stream_id.clone(),
            channel_id: self.channel_id,
            publisher_session: self.publisher_session,
            publisher_name: self.publisher_name.clone(),
            label: self.label.clone(),
            quality_summary: self.quality_summary.clone(),
            has_audio: self.has_audio,
            password_protected: self.password_protected,
            unlocked: self.unlocked,
            subscribed: self.subscribed,
            local_owned: self.local_owned,
            invite_url: self.invite_url.clone(),
            audio_gain_millis: self.audio_gain_millis,
            audio_muted: self.audio_muted,
        }
    }
}

impl fmt::Debug for DiscoveredChannelStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiscoveredChannelStream")
            .field("stream_id", &self.stream_id)
            .field("room_id", &self.room_id)
            .field("channel_id", &self.channel_id)
            .field("publisher_session", &self.publisher_session)
            .field("publisher_name", &self.publisher_name)
            .field("label", &self.label)
            .field("quality_summary", &self.quality_summary)
            .field("has_audio", &self.has_audio)
            .field("password_protected", &self.password_protected)
            .field("unlocked", &self.unlocked)
            .field("password_mode", &self.password_mode)
            .field("subscribed", &self.subscribed)
            .field("local_owned", &self.local_owned)
            .field("audio_gain_millis", &self.audio_gain_millis)
            .field("audio_muted", &self.audio_muted)
            .finish()
    }
}

/// Active local screen share metadata tracked by [`ChannelStreamLifecycle`].
#[derive(Clone, PartialEq, Eq)]
pub struct LocalShareConfig {
    pub stream_id: String,
    pub room_id: Option<VdoRoomId>,
    pub channel_id: u32,
    pub label: String,
    pub quality_summary: String,
    pub has_audio: bool,
    pub password_mode: PasswordMode,
    pub include_password_in_invite: bool,
    pub channel_switch_policy: VdoChannelSwitchPolicy,
}

impl LocalShareConfig {
    /// Builds the announcement formatter input borrowing this share's fields.
    pub fn announcement_input(&self) -> AnnouncementInput<'_> {
        AnnouncementInput {
            stream_id: &self.stream_id,
            room_id: self.room_id.as_ref().map(VdoRoomId::as_str),
            label: &self.label,
            quality_summary: &self.quality_summary,
            has_audio: self.has_audio,
            password_mode: &self.password_mode,
            include_password_in_invite: self.include_password_in_invite,
        }
    }
}

impl fmt::Debug for LocalShareConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalShareConfig")
            .field("stream_id", &self.stream_id)
            .field("room_id", &self.room_id)
            .field("channel_id", &self.channel_id)
            .field("label", &self.label)
            .field("quality_summary", &self.quality_summary)
            .field("has_audio", &self.has_audio)
            .field("password_mode", &self.password_mode)
            .field(
                "include_password_in_invite",
                &self.include_password_in_invite,
            )
            .field("channel_switch_policy", &self.channel_switch_policy)
            .finish()
    }
}

/// Pure side-effect commands emitted by [`ChannelStreamLifecycle`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LifecycleAction {
    SendChannelMessage { channel_id: u32, body: String },
    StopLocalShare { stream_id: String },
    UnsubscribeStream(String),
    EmitDiscoveredChannels(Vec<u32>),
    RequestPassword(String),
}
