//! Inbound VDO.ninja URL extraction and `#emumble=v1` fragment parser.

use std::collections::HashSet;

use emumble_core::events::SanitizedTextMessage;
use url::Url;

use super::parse_helpers::{extract_urls_from_text, format_query_quality, parse_emumble_fragment};
use super::{DEFAULT_VDO_HOSTS, is_valid_safe_token};
use crate::discovery::{DiscoveryOp, ParsedVdoLink};
use crate::protocol::sanitize::{PasswordMode, sanitize_label};
use crate::traits::{MAX_STREAM_ID_LEN, VdoRoomId};

enum QueryPassword {
    Omitted,
    Disabled,
    Custom(String),
}

/// Parses VDO.ninja stream links from a [`SanitizedTextMessage`] using [`DEFAULT_VDO_HOSTS`].
pub fn parse_vdo_messages(message: &SanitizedTextMessage) -> Vec<ParsedVdoLink> {
    parse_vdo_messages_with_hosts(message, DEFAULT_VDO_HOSTS)
}

/// Parses VDO.ninja stream links from a [`SanitizedTextMessage`] using custom allowed hosts.
pub fn parse_vdo_messages_with_hosts(
    message: &SanitizedTextMessage,
    allowed_hosts: &[&str],
) -> Vec<ParsedVdoLink> {
    let mut candidates = Vec::new();
    for block in &message.spans {
        for span in &block.spans {
            if let Some(href) = &span.link_href {
                candidates.push(href.clone());
            }
            extract_urls_from_text(&span.text, &mut candidates);
        }
    }
    if message.spans.is_empty() && !message.html.is_empty() {
        let unescaped = message.html.replace("&amp;", "&");
        extract_urls_from_text(&unescaped, &mut candidates);
    }

    let mut seen = HashSet::new();
    let mut parsed = Vec::new();
    for candidate in candidates {
        if !seen.insert(candidate.clone()) {
            continue;
        }
        if let Some(link) = parse_vdo_url(&candidate, allowed_hosts) {
            parsed.push(link);
        }
    }
    parsed
}

/// Parses a single `http://` or `https://` VDO.ninja viewer URL into a [`ParsedVdoLink`].
pub fn parse_vdo_url(raw_url: &str, allowed_hosts: &[&str]) -> Option<ParsedVdoLink> {
    let url = Url::parse(raw_url.trim()).ok()?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    let host = url.host_str()?;
    if !allowed_hosts.iter().any(|h| host.eq_ignore_ascii_case(h)) {
        return None;
    }

    let mut stream_id: Option<String> = None;
    let mut query_room: Option<VdoRoomId> = None;
    let mut raw_query_pw: Option<String> = None;
    let mut query_label: Option<String> = None;
    let mut query_codec: Option<String> = None;
    let mut query_bitrate: Option<String> = None;
    let mut query_audio = false;

    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "view" => {
                if !is_valid_safe_token(value.as_ref(), MAX_STREAM_ID_LEN) {
                    return None;
                }
                stream_id = Some(value.into_owned());
            }
            "room" if !value.is_empty() => {
                query_room = Some(VdoRoomId::parse(value.as_ref()).ok()?);
            }
            "password" if !value.is_empty() => {
                raw_query_pw = Some(value.into_owned());
            }
            "label" if !value.is_empty() => {
                let cleaned = sanitize_label(value.as_ref());
                if !cleaned.is_empty() {
                    query_label = Some(cleaned);
                }
            }
            "codec" if !value.is_empty() => query_codec = Some(value.into_owned()),
            "bitrate" if !value.is_empty() => query_bitrate = Some(value.into_owned()),
            "audio" if value.as_ref() == "1" || value.eq_ignore_ascii_case("true") => {
                query_audio = true;
            }
            _ => {}
        }
    }

    let stream_id = stream_id?;
    let frag = match url.fragment().filter(|f| f.starts_with("emumble=v1")) {
        Some(f) => Some(parse_emumble_fragment(f, &stream_id)?),
        None => None,
    };

    let (op, frag_room, frag_label, frag_quality, frag_audio, frag_pw, frag_np) = match frag {
        Some(f) => (
            f.op,
            f.room_id,
            f.label,
            f.quality,
            f.has_audio,
            f.password_protected,
            f.no_password,
        ),
        None => (DiscoveryOp::Start, None, None, None, None, None, None),
    };

    if let (Some(qr), Some(fr)) = (&query_room, &frag_room)
        && qr != fr
    {
        return None;
    }
    let room_id = query_room.or(frag_room);

    let query_pw = match raw_query_pw {
        Some(v) if frag_pw == Some(true) && frag_np != Some(true) => QueryPassword::Custom(v),
        Some(v) if v.eq_ignore_ascii_case("false") || v == "0" || v.eq_ignore_ascii_case("off") => {
            QueryPassword::Disabled
        }
        Some(v) => QueryPassword::Custom(v),
        None => QueryPassword::Omitted,
    };

    let (password_protected, unlocked, password_mode) = match query_pw {
        QueryPassword::Custom(pw) => (true, true, Some(PasswordMode::Custom(pw))),
        QueryPassword::Disabled => (false, true, Some(PasswordMode::Disabled)),
        QueryPassword::Omitted if frag_np == Some(true) => {
            (false, true, Some(PasswordMode::Disabled))
        }
        QueryPassword::Omitted if frag_pw == Some(true) => (true, false, None),
        QueryPassword::Omitted => (false, true, Some(PasswordMode::Default)),
    };

    let label = frag_label
        .filter(|s| !s.is_empty())
        .or(query_label)
        .unwrap_or_else(|| "Screen Share".to_owned());
    let quality_summary =
        frag_quality.unwrap_or_else(|| format_query_quality(query_codec, query_bitrate));
    let has_audio = frag_audio.unwrap_or(query_audio);

    let mut clean_url = url;
    clean_url.set_fragment(None);

    Some(ParsedVdoLink {
        op,
        stream_id,
        room_id,
        label,
        quality_summary,
        has_audio,
        password_protected,
        unlocked,
        password_mode,
        invite_url: clean_url.into(),
    })
}
