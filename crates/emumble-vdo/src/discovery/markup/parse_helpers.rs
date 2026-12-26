//! Low-level URL scanning, percent-decoding, and `#emumble=v1` fragment parsing.

use super::{is_valid_safe_token, sanitize_badge_text};
use crate::discovery::DiscoveryOp;
use crate::protocol::sanitize::sanitize_label;
use crate::traits::VdoRoomId;

pub(super) struct FragmentFields {
    pub op: DiscoveryOp,
    pub room_id: Option<VdoRoomId>,
    pub label: Option<String>,
    pub quality: Option<String>,
    pub has_audio: Option<bool>,
    pub password_protected: Option<bool>,
    pub no_password: Option<bool>,
}

pub(super) fn parse_emumble_fragment(fragment: &str, expected_sid: &str) -> Option<FragmentFields> {
    let mut op: Option<DiscoveryOp> = None;
    let mut room_id: Option<VdoRoomId> = None;
    let mut label: Option<String> = None;
    let mut quality: Option<String> = None;
    let mut has_audio: Option<bool> = None;
    let mut password_protected: Option<bool> = None;
    let mut no_password: Option<bool> = None;

    for part in fragment.split(';').skip(1) {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        match k {
            "op" => {
                op = match v {
                    "start" => Some(DiscoveryOp::Start),
                    "stop" => Some(DiscoveryOp::Stop),
                    _ => return None,
                };
            }
            "sid" => {
                if v != expected_sid || !is_valid_safe_token(v, crate::traits::MAX_STREAM_ID_LEN) {
                    return None;
                }
            }
            "r" if !v.is_empty() => {
                room_id = Some(VdoRoomId::parse(v).ok()?);
            }
            "lbl" => label = Some(sanitize_label(&percent_decode(v))),
            "q" => quality = Some(sanitize_badge_text(&percent_decode(v))),
            "a" => has_audio = parse_flag(v),
            "pw" => password_protected = parse_flag(v),
            "np" => no_password = parse_flag(v),
            _ => {}
        }
    }

    Some(FragmentFields {
        op: op?,
        room_id,
        label,
        quality,
        has_audio,
        password_protected,
        no_password,
    })
}

fn parse_flag(v: &str) -> Option<bool> {
    match v {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

pub(super) fn extract_urls_from_text(text: &str, out: &mut Vec<String>) {
    let lower = text.to_ascii_lowercase();
    let mut pos = 0;
    while pos < lower.len() {
        let rest_lower = &lower[pos..];
        let next = [rest_lower.find("https://"), rest_lower.find("http://")]
            .into_iter()
            .flatten()
            .min();
        let Some(offset) = next else {
            break;
        };
        let start = pos + offset;
        let slice = &text[start..];
        let end = slice
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '`'))
            .unwrap_or(slice.len());
        let trimmed = trim_trailing_sentence_punct(&slice[..end]);
        if !trimmed.is_empty() {
            out.push(trimmed.to_owned());
        }
        pos = start + end.max(1);
    }
}

fn trim_trailing_sentence_punct(mut s: &str) -> &str {
    loop {
        if let Some(stripped) = s.strip_suffix(['.', ',', ';', ':', '!']) {
            s = stripped;
        } else if let Some(stripped) = s.strip_suffix(')')
            && s.matches('(').count() < s.matches(')').count()
        {
            s = stripped;
        } else {
            break;
        }
    }
    s
}

pub(super) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(super) fn format_query_quality(codec: Option<String>, bitrate: Option<String>) -> String {
    let codec = codec.map(|c| sanitize_badge_text(&c)).unwrap_or_default();
    let bitrate = bitrate.map(|b| sanitize_badge_text(&b)).unwrap_or_default();
    match (codec.is_empty(), bitrate.is_empty()) {
        (false, false) => format!("{} {bitrate} kbps", codec.to_ascii_uppercase()),
        (false, true) => codec.to_ascii_uppercase(),
        (true, false) => format!("{bitrate} kbps"),
        (true, true) => String::new(),
    }
}
