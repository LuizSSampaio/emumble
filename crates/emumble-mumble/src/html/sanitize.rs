//! Ammonia-based HTML sanitizer and inline `data:image/...;base64` image helpers.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use ammonia::{Builder, UrlRelative};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::ALLOWED_URL_SCHEMES;
use super::rich_text::{extract_attribute, find_tag_end};

/// Maximum decoded image payload accepted in chat messages (1 MiB).
pub const MAX_CHAT_IMAGE_BYTES: usize = 1024 * 1024;

/// MIME types accepted for inline chat images.
pub const SUPPORTED_IMAGE_MIMES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

static MUMBLE_SANITIZER: LazyLock<Builder<'static>> = LazyLock::new(|| {
    let tags = HashSet::from([
        "a",
        "b",
        "strong",
        "i",
        "em",
        "u",
        "p",
        "br",
        "ul",
        "ol",
        "li",
        "code",
        "pre",
        "blockquote",
        "span",
    ]);
    let clean_content_tags = HashSet::from(["script", "style", "iframe", "object", "embed"]);
    let tag_attributes = HashMap::from([("a", HashSet::from(["href"]))]);
    let url_schemes: HashSet<&'static str> = ALLOWED_URL_SCHEMES
        .iter()
        .filter_map(|s| s.strip_suffix("://"))
        .collect();

    let mut builder = Builder::default();
    builder
        .tags(tags)
        .clean_content_tags(clean_content_tags)
        .tag_attributes(tag_attributes)
        .generic_attributes(HashSet::new())
        .url_schemes(url_schemes)
        .url_relative(UrlRelative::Deny)
        .strip_comments(true);
    builder
});

/// Sanitizes untrusted Mumble HTML according to server `allow_html` policy.
///
/// When `allow_html` is `true`, only a strict safe subset of inline/block formatting tags,
/// `http`/`https`/`mumble` links, and validated inline raster `data:image` tags are retained;
/// active content (`script`, `style`, `iframe`, `object`, `embed`, `on*`, `style`) and
/// remote/unsafe images are stripped.
/// When `allow_html` is `false`, special HTML characters are escaped into plain safe text.
pub fn sanitize_mumble_html(raw: &str, allow_html: bool) -> String {
    if allow_html {
        let (protected, images) = protect_valid_images(raw);
        let mut clean = MUMBLE_SANITIZER.clean(&protected).to_string();
        for (token, image_html) in images {
            clean = clean.replace(&token, &image_html);
        }
        clean
    } else {
        escape_plain_text(raw)
    }
}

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

fn canonical_image_data_uri(src: &str) -> Option<String> {
    let (mime, bytes) = decode_image_data_uri(src)?;
    Some(format!("data:{mime};base64,{}", STANDARD.encode(&bytes)))
}

/// Builds the Mumble HTML payload for an inline image message.
pub fn image_message_html(mime: &str, bytes: &[u8]) -> Option<String> {
    let uri = encode_image_data_uri(mime, bytes)?;
    Some(format!("<img src=\"{uri}\"/>"))
}

/// Scans HTML for safe inline image tags and returns canonical data URIs in document order.
pub fn extract_image_sources(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    scan_img_tags(html, |_start, _end, canonical_uri| {
        if let Some(uri) = canonical_uri {
            out.push(uri);
        }
    });
    out
}

/// Returns `true` when the HTML contains at least one safe inline image message.
pub fn contains_image_message(html: &str) -> bool {
    let mut found = false;
    scan_img_tags(html, |_start, _end, canonical_uri| {
        if canonical_uri.is_some() {
            found = true;
        }
    });
    found
}

fn protect_valid_images(raw: &str) -> (String, Vec<(String, String)>) {
    let mut prefix = "\u{1f5bc}EMUMBLEIMGX".to_owned();
    while raw.contains(&prefix) {
        prefix.push('X');
    }
    let mut out = String::with_capacity(raw.len());
    let mut images = Vec::new();
    let mut cursor = 0;
    scan_img_tags(raw, |start, end, canonical_uri| {
        out.push_str(&raw[cursor..start]);
        if let Some(uri) = canonical_uri {
            let token = format!("{prefix}{:06}", images.len());
            out.push_str(&token);
            images.push((token, format!("<img src=\"{uri}\"/>")));
        }
        cursor = end;
    });
    out.push_str(&raw[cursor..]);
    (out, images)
}

/// Scans `<img ...>` tags outside quoted attribute values, invoking `on_img(start, end, uri)`.
fn scan_img_tags(html: &str, mut on_img: impl FnMut(usize, usize, Option<String>)) {
    let bytes = html.as_bytes();
    let mut i = 0;
    let mut in_tag = false;
    let mut quote: Option<u8> = None;

    while i < bytes.len() {
        let b = bytes[i];
        if in_tag {
            match (quote, b) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, b'"' | b'\'') => quote = Some(b),
                (None, b'>') => {
                    in_tag = false;
                    i += 1;
                    continue;
                }
                (None, b'<') => {
                    // Malformed unclosed tag; restart tag inspection at this '<'.
                    in_tag = false;
                    continue;
                }
                _ => {}
            }
            i += 1;
            continue;
        }

        if b == b'<' {
            if is_img_tag_start(&html[i..]) {
                let Some(end_rel) = find_tag_end(&html[i..]) else {
                    break;
                };
                let end = i + end_rel + 1;
                let canonical_uri = extract_attribute(&html[i..end], "src")
                    .and_then(|src| canonical_image_data_uri(&src));
                on_img(i, end, canonical_uri);
                i = end;
                continue;
            }
            in_tag = true;
        }
        i += 1;
    }
}

fn is_img_tag_start(slice: &str) -> bool {
    let Some(head) = slice.get(..4) else {
        return false;
    };
    if !head.eq_ignore_ascii_case("<img") {
        return false;
    }
    slice[4..]
        .chars()
        .next()
        .is_some_and(|next| next.is_ascii_whitespace() || next == '/' || next == '>')
}

fn escape_plain_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}
