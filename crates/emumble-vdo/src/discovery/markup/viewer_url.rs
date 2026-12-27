//! Shared VDO.ninja viewer URL construction for announcements and local invites.

use crate::protocol::sanitize::{PasswordMode, sanitize_password};

const DEFAULT_VIEWER_ORIGIN: &str = "https://vdo.ninja/";

/// Builds the viewer URL for `stream_id`, optionally including room and password parameters.
pub(crate) fn build_viewer_url(
    stream_id: &str,
    room_id: Option<&str>,
    pw_mode: &PasswordMode,
    include_password: bool,
) -> String {
    let mut url = format!("{DEFAULT_VIEWER_ORIGIN}?view={stream_id}");
    if let Some(room) = room_id {
        url.push_str("&room=");
        url.push_str(room);
    }
    match pw_mode {
        PasswordMode::Disabled => url.push_str("&password=false"),
        PasswordMode::Custom(pw) if include_password => {
            let encoded = sanitize_password(pw);
            if !encoded.is_empty() {
                url.push_str("&password=");
                url.push_str(&encoded);
            }
        }
        PasswordMode::Default | PasswordMode::Custom(_) => {}
    }
    url
}
