//! Mumble session state mirror, ACL permissions, user actions, and admin commands.

mod actions;
mod admin;
mod events;
mod mapping;
mod packet_tap;
pub mod permissions;
mod state_mirror;
#[cfg(test)]
mod tests;

use emumble_core::error::EmumbleError;
use thiserror::Error;

pub use actions::{
    join_channel, query_acl, query_permissions, query_user_list, request_user_stats, send_text,
    send_text_with_limit, send_voice_target, set_access_tokens, set_comment, set_self_deaf,
    set_self_mute,
};
pub use admin::{
    apply_admin_user_action, ban_user, create_channel, edit_channel, kick_user, query_ban_list,
    register_self, remove_channel, replace_ban_list, update_registered_user,
};
pub use events::EventTranslator;
pub use packet_tap::{SessionPacketTap, decode_suggest_config};
pub use permissions::{
    BAN, ENTER, KICK, LINK_CHANNEL, LISTEN, MAKE_CHANNEL, MAKE_TEMP_CHANNEL, MOVE, MUTE_DEAFEN,
    REGISTER, RESET_USER_CONTENT, SELF_REGISTER, SPEAK, TEXT_MESSAGE, TRAVERSE, WHISPER, WRITE,
    has_permission,
};
pub use state_mirror::ServerStateMirror;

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
