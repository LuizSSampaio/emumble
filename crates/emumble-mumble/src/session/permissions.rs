//! Mumble ACL permission bitmask constants and flag helpers.

pub use mumble_client_protocol::permissions::{
    BAN, ENTER, KICK, LINK_CHANNEL, LISTEN, MAKE_CHANNEL, MAKE_TEMP_CHANNEL, MOVE, MUTE_DEAFEN,
    REGISTER, RESET_USER_CONTENT, SELF_REGISTER, SPEAK, TEXT_MESSAGE, TRAVERSE, WHISPER, WRITE,
};

/// Returns `true` when all permission bits in `flag` are set in `mask`.
#[inline]
pub const fn has_permission(mask: u32, flag: u32) -> bool {
    flag != 0 && (mask & flag) == flag
}
