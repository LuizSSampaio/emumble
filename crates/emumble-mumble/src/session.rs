//! Mumble session state mirror, ACL permissions, user actions, and admin commands.

mod commands;
mod mapping;
mod state;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use emumble_core::error::EmumbleError;
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::{PacketTap, TapDirection, TappedFrame, proto};
use prost::Message as _;
use thiserror::Error;

pub use commands::{
    apply_admin_user_action, ban_user, create_channel, edit_channel, join_channel, kick_user,
    query_acl, query_ban_list, query_permissions, query_user_list, register_self, remove_channel,
    replace_ban_list, request_user_stats, send_text, send_text_with_limit, send_voice_target,
    set_access_tokens, set_comment, set_self_deaf, set_self_mute, update_registered_user,
};
pub use permissions::{
    BAN, ENTER, KICK, LINK_CHANNEL, LISTEN, MAKE_CHANNEL, MAKE_TEMP_CHANNEL, MOVE, MUTE_DEAFEN,
    REGISTER, RESET_USER_CONTENT, SELF_REGISTER, SPEAK, TEXT_MESSAGE, TRAVERSE, WHISPER, WRITE,
    has_permission,
};
pub use state::{EventTranslator, ServerStateMirror};

/// Mumble ACL permission bitmask constants and flag helpers.
pub mod permissions {
    pub use mumble_client_protocol::permissions::{
        BAN, ENTER, KICK, LINK_CHANNEL, LISTEN, MAKE_CHANNEL, MAKE_TEMP_CHANNEL, MOVE, MUTE_DEAFEN,
        REGISTER, RESET_USER_CONTENT, SELF_REGISTER, SPEAK, TEXT_MESSAGE, TRAVERSE, WHISPER, WRITE,
    };

    /// Returns `true` when all permission bits in `flag` are set in `mask`.
    #[inline]
    pub const fn has_permission(mask: u32, flag: u32) -> bool {
        flag != 0 && (mask & flag) == flag
    }
}

/// Errors produced by Mumble session state, validation, or command translation.
#[derive(Debug, Error)]
pub enum SessionError {
    #[error("mumble command failed: {0}")]
    Command(#[from] mumble_client_protocol::CommandError),

    #[error("user removal failed: {0}")]
    UserRemove(#[from] mumble_client_protocol::UserRemoveError),

    #[error("invalid session request: {0}")]
    Validation(String),

    #[error("text message length {actual} exceeds server limit {limit}")]
    MessageTooLong { limit: u32, actual: usize },

    #[error("failed to decode control frame: {0}")]
    Decode(#[from] prost::DecodeError),
}

impl From<SessionError> for EmumbleError {
    fn from(err: SessionError) -> Self {
        Self::Protocol(err.to_string())
    }
}

/// Packet tap observing control frames (including `SuggestConfig` wire frames).
#[derive(Debug)]
pub struct SessionPacketTap {
    enabled: AtomicBool,
    suggest_config_frames: AtomicU64,
}

impl Default for SessionPacketTap {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionPacketTap {
    pub fn new() -> Self {
        Self {
            enabled: AtomicBool::new(true),
            suggest_config_frames: AtomicU64::new(0),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
    }

    pub fn suggest_config_frames_seen(&self) -> u64 {
        self.suggest_config_frames.load(Ordering::Acquire)
    }
}

impl PacketTap for SessionPacketTap {
    fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    fn on_frame(&self, frame: TappedFrame) {
        if frame.direction == TapDirection::Received
            && frame.kind == MessageType::SuggestConfig as u16
        {
            self.suggest_config_frames.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Decodes a raw `SuggestConfig` protobuf payload from a `MessageType::SuggestConfig` frame.
pub fn decode_suggest_config(payload: &[u8]) -> Result<proto::SuggestConfig, SessionError> {
    Ok(proto::SuggestConfig::decode(payload)?)
}
