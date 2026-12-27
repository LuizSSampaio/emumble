//! Ammonia-based HTML sanitizer for untrusted Mumble chat, comments, and descriptions.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use ammonia::{Builder, UrlRelative};

use super::image::{decode_image_data_uri, encode_image_data_uri};
use super::parser_helpers::{extract_attribute, find_tag_end};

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
    let url_schemes = HashSet::from(["http", "https", "mumble"]);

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

fn protect_valid_images(raw: &str) -> (String, Vec<(String, String)>) {
    let lower = raw.to_ascii_lowercase();
    let mut prefix = "\u{1f5bc}EMUMBLEIMGX".to_owned();
    while raw.contains(&prefix) {
        prefix.push('X');
    }
    let mut out = String::with_capacity(raw.len());
    let mut images = Vec::new();
    let mut pos = 0;
    while pos < raw.len() {
        let Some(rel) = lower[pos..].find("<img") else {
            out.push_str(&raw[pos..]);
            break;
        };
        let start = pos + rel;
        let after = &lower[start + 4..];
        let Some(next) = after.chars().next() else {
            out.push_str(&raw[pos..]);
            break;
        };
        if !(next.is_ascii_whitespace() || next == '/' || next == '>') {
            out.push_str(&raw[pos..start + 4]);
            pos = start + 4;
            continue;
        }
        out.push_str(&raw[pos..start]);
        let Some(end_rel) = find_tag_end(&raw[start..]) else {
            out.push_str(&raw[start..]);
            break;
        };
        let end = start + end_rel + 1;
        let tag = &raw[start..end];
        if let Some(src) = extract_attribute(tag, "src")
            && let Some((mime, bytes)) = decode_image_data_uri(&src)
            && let Some(uri) = encode_image_data_uri(mime, &bytes)
        {
            let token = format!("{prefix}{:06}", images.len());
            out.push_str(&token);
            images.push((token, format!("<img src=\"{uri}\"/>")));
        }
        pos = end;
    }
    (out, images)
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
