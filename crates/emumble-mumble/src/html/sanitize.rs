//! Ammonia-based HTML sanitizer for untrusted Mumble chat, comments, and descriptions.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use ammonia::{Builder, UrlRelative};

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
/// When `allow_html` is `true`, only a strict safe subset of inline/block formatting tags
/// and `http`/`https`/`mumble` links are retained; active content (`script`, `style`,
/// `iframe`, `object`, `embed`, `img`, `on*`, `style`) is stripped.
/// When `allow_html` is `false`, special HTML characters are escaped into plain safe text.
pub fn sanitize_mumble_html(raw: &str, allow_html: bool) -> String {
    if allow_html {
        MUMBLE_SANITIZER.clean(raw).to_string()
    } else {
        escape_plain_text(raw)
    }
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
