//! Murmur-safe `TextMessage` formatting and inbound VDO.ninja URL extraction.

mod format;
mod parse;
mod parse_helpers;
mod render;
mod viewer_url;

/// Default viewer hostnames accepted when parsing VDO.ninja stream announcements.
pub const DEFAULT_VDO_HOSTS: &[&str] = &["vdo.ninja", "www.vdo.ninja"];

pub use format::{format_announcement, format_stop_announcement};
pub use parse::{parse_vdo_messages, parse_vdo_messages_with_hosts, parse_vdo_url};
pub(crate) use viewer_url::build_viewer_url;

pub(super) fn sanitize_badge_text(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(super) fn is_valid_safe_token(raw: &str, max_len: usize) -> bool {
    !raw.is_empty()
        && raw.len() <= max_len
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
