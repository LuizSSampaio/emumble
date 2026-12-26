//! Outbound Murmur-safe `TextMessage` formatting for VDO.ninja announcements.

use emumble_core::error::EmumbleError;
use emumble_core::events::MumbleServerConfig;

use super::render::{
    format_badge, render_text_message, truncate_chars, truncate_label_with_ellipsis,
};
use super::{is_valid_safe_token, sanitize_badge_text};
use crate::discovery::{AnnouncementInput, DiscoveryOp};
use crate::protocol::sanitize::{
    PasswordMode, encode_uri_component, sanitize_label, sanitize_password,
};
use crate::traits::{MAX_STREAM_ID_LEN, VdoError, VdoRoomId};

const DEFAULT_VIEWER_ORIGIN: &str = "https://vdo.ninja/";

/// Formats a Murmur-safe stream start announcement honoring `allow_html` and `message_length`.
pub fn format_announcement(
    input: &AnnouncementInput<'_>,
    config: &MumbleServerConfig,
) -> Result<String, EmumbleError> {
    format_with_op(input, DiscoveryOp::Start, config)
}

/// Formats a Murmur-safe stream stop announcement honoring `allow_html` and `message_length`.
pub fn format_stop_announcement(
    stream_id: &str,
    room_id: Option<&str>,
    label: &str,
    config: &MumbleServerConfig,
) -> Result<String, EmumbleError> {
    let input = AnnouncementInput {
        stream_id,
        room_id,
        label,
        quality_summary: "",
        has_audio: false,
        password_mode: &PasswordMode::Default,
        include_password_in_invite: false,
    };
    format_with_op(&input, DiscoveryOp::Stop, config)
}

fn format_with_op(
    input: &AnnouncementInput<'_>,
    op: DiscoveryOp,
    config: &MumbleServerConfig,
) -> Result<String, EmumbleError> {
    if !is_valid_safe_token(input.stream_id, MAX_STREAM_ID_LEN) {
        return Err(VdoError::Validation(
            "stream_id must be a non-empty ASCII alphanumeric/'_'/'-' token".to_owned(),
        )
        .into());
    }
    let room_id = input
        .room_id
        .filter(|r| !r.is_empty())
        .map(VdoRoomId::parse)
        .transpose()
        .map_err(EmumbleError::from)?;
    let sanitized_label = sanitize_label(input.label);
    if sanitized_label.is_empty() {
        return Err(VdoError::Validation("label must not be empty".to_owned()).into());
    }
    let sanitized_quality = sanitize_badge_text(input.quality_summary);
    let base_url = build_base_url(
        input.stream_id,
        room_id.as_ref().map(VdoRoomId::as_str),
        input.password_mode,
        input.include_password_in_invite,
    );

    let build_url = |frag_lbl: &str, qual: &str| -> String {
        let frag = build_fragment(
            op,
            input.stream_id,
            frag_lbl,
            qual,
            input.has_audio,
            input.password_mode,
            room_id.as_ref().map(VdoRoomId::as_str),
        );
        format!("{base_url}#{frag}")
    };

    let render = |allow_html: bool,
                  vis_lbl: &str,
                  frag_lbl: &str,
                  qual: &str,
                  include_badges: bool|
     -> String {
        let full_url = build_url(frag_lbl, qual);
        let badge = if op == DiscoveryOp::Stop || !include_badges {
            String::new()
        } else {
            format_badge(qual, input.has_audio, input.password_mode)
        };
        render_text_message(allow_html, op, vis_lbl, &badge, &full_url)
    };

    let full = render(
        config.allow_html,
        &sanitized_label,
        &sanitized_label,
        &sanitized_quality,
        true,
    );
    let Some(limit) = config.message_length.filter(|&n| n > 0).map(|n| n as usize) else {
        return Ok(full);
    };
    if full.len() <= limit {
        return Ok(full);
    }

    if config.allow_html
        && let Some(fitted) =
            try_fit_with_mode(&render, true, &sanitized_label, &sanitized_quality, limit)
    {
        return Ok(fitted);
    }
    if let Some(fitted) =
        try_fit_with_mode(&render, false, &sanitized_label, &sanitized_quality, limit)
    {
        return Ok(fitted);
    }

    let bare_url = build_url("", "");
    if bare_url.len() <= limit {
        return Ok(bare_url);
    }

    Err(VdoError::Validation(format!(
        "VDO announcement minimal URL exceeds server message_length limit of {limit}"
    ))
    .into())
}

fn try_fit_with_mode(
    render: &impl Fn(bool, &str, &str, &str, bool) -> String,
    allow_html: bool,
    sanitized_label: &str,
    sanitized_quality: &str,
    limit: usize,
) -> Option<String> {
    let full = render(
        allow_html,
        sanitized_label,
        sanitized_label,
        sanitized_quality,
        true,
    );
    if full.len() <= limit {
        return Some(full);
    }
    let no_qual = render(allow_html, sanitized_label, sanitized_label, "", true);
    if no_qual.len() <= limit {
        return Some(no_qual);
    }
    let total_chars = sanitized_label.chars().count();
    for keep in (0..=total_chars).rev() {
        let vis = truncate_label_with_ellipsis(sanitized_label, keep);
        let candidate = render(allow_html, &vis, sanitized_label, "", false);
        if candidate.len() <= limit {
            return Some(candidate);
        }
    }
    for keep in (0..=total_chars).rev() {
        let vis = truncate_label_with_ellipsis(sanitized_label, keep);
        let frag_lbl = truncate_chars(sanitized_label, keep);
        let candidate = render(allow_html, &vis, &frag_lbl, "", false);
        if candidate.len() <= limit {
            return Some(candidate);
        }
    }
    let minimal = render(allow_html, "", "", "", false);
    (minimal.len() <= limit).then_some(minimal)
}

fn build_base_url(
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

fn build_fragment(
    op: DiscoveryOp,
    stream_id: &str,
    label: &str,
    quality: &str,
    has_audio: bool,
    pw_mode: &PasswordMode,
    room_id: Option<&str>,
) -> String {
    let op_str = match op {
        DiscoveryOp::Start => "start",
        DiscoveryOp::Stop => "stop",
    };
    let (pw, np) = match pw_mode {
        PasswordMode::Default => (0, 0),
        PasswordMode::Disabled => (0, 1),
        PasswordMode::Custom(_) => (1, 0),
    };
    let a = u8::from(has_audio);
    let mut frag = format!(
        "emumble=v1;op={op_str};sid={stream_id};lbl={};q={};a={a};pw={pw};np={np}",
        encode_uri_component(label),
        encode_uri_component(quality),
    );
    if let Some(room) = room_id {
        frag.push_str(";r=");
        frag.push_str(room);
    }
    frag
}
