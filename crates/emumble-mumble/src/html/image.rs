//! Safe inline `data:image/...;base64` chat image validation and rendering helpers.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::parser_helpers::{extract_attribute, find_tag_end};

/// Maximum decoded image payload accepted in chat messages (1 MiB).
pub const MAX_CHAT_IMAGE_BYTES: usize = 1024 * 1024;

/// MIME types accepted for inline chat images.
pub const SUPPORTED_IMAGE_MIMES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// Detects a supported raster image MIME type from the payload magic bytes.
pub fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

fn canonical_mime(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "image/png" => Some("image/png"),
        "image/jpeg" | "image/jpg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        _ => None,
    }
}

/// Validates and decodes an inline `data:image/...;base64,<payload>` URI.
///
/// Rejects unsupported MIME types, invalid base64, payloads over
/// [`MAX_CHAT_IMAGE_BYTES`], and payloads whose magic bytes do not match the declared type.
pub fn decode_image_data_uri(src: &str) -> Option<(&'static str, Vec<u8>)> {
    let (scheme, rest) = src.trim().split_once(':')?;
    if !scheme.eq_ignore_ascii_case("data") {
        return None;
    }
    let (meta, payload) = rest.split_once(',')?;
    let meta_lower = meta.trim().to_ascii_lowercase();
    let mime_part = meta_lower.strip_suffix(";base64")?;
    let mime = canonical_mime(mime_part)?;
    let payload = payload.trim();
    if payload.is_empty() || payload.len() > MAX_CHAT_IMAGE_BYTES.div_ceil(3) * 4 + 4 {
        return None;
    }
    let bytes = STANDARD.decode(payload).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_CHAT_IMAGE_BYTES {
        return None;
    }
    if sniff_image_mime(&bytes) != Some(mime) {
        return None;
    }
    Some((mime, bytes))
}

/// Encodes a supported raster image into a canonical data URI.
pub fn encode_image_data_uri(mime: &str, bytes: &[u8]) -> Option<String> {
    let mime = canonical_mime(mime)?;
    if bytes.is_empty() || bytes.len() > MAX_CHAT_IMAGE_BYTES {
        return None;
    }
    if sniff_image_mime(bytes) != Some(mime) {
        return None;
    }
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

/// Builds the Mumble HTML payload for an inline image message.
pub fn image_message_html(mime: &str, bytes: &[u8]) -> Option<String> {
    let uri = encode_image_data_uri(mime, bytes)?;
    Some(format!("<img src=\"{uri}\"/>"))
}

fn is_img_tag_boundary(c: char) -> bool {
    c.is_ascii_whitespace() || c == '/' || c == '>'
}

/// Scans HTML for safe inline image tags and returns canonical data URIs in document order.
pub fn extract_image_sources(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < html.len() {
        let Some(rel) = lower[pos..].find("<img") else {
            break;
        };
        let start = pos + rel;
        let after = &lower[start + 4..];
        let Some(next) = after.chars().next() else {
            break;
        };
        if !is_img_tag_boundary(next) {
            pos = start + 4;
            continue;
        }
        let Some(end_rel) = find_tag_end(&html[start..]) else {
            break;
        };
        let end = start + end_rel + 1;
        if let Some(src) = extract_attribute(&html[start..end], "src")
            && let Some((mime, bytes)) = decode_image_data_uri(&src)
            && let Some(uri) = encode_image_data_uri(mime, &bytes)
        {
            out.push(uri);
        }
        pos = end;
    }
    out
}

/// Returns `true` when the HTML contains at least one safe inline image message.
pub fn contains_image_message(html: &str) -> bool {
    !extract_image_sources(html).is_empty()
}
