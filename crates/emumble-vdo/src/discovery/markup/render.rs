//! HTML/plain rendering and truncation helpers for VDO.ninja announcements.

use crate::discovery::DiscoveryOp;
use crate::protocol::sanitize::PasswordMode;

pub(super) fn format_badge(quality: &str, has_audio: bool, pw_mode: &PasswordMode) -> String {
    let mut parts = Vec::new();
    if !quality.is_empty() {
        parts.push(quality);
    }
    if has_audio {
        parts.push("audio");
    }
    if matches!(pw_mode, PasswordMode::Custom(_)) {
        parts.push("locked");
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" [{}]", parts.join(", "))
    }
}

pub(super) fn render_text_message(
    allow_html: bool,
    op: DiscoveryOp,
    label: &str,
    badge: &str,
    url: &str,
) -> String {
    let verb = match op {
        DiscoveryOp::Start => "Screen Share:",
        DiscoveryOp::Stop => "Screen Share Stopped:",
    };
    if allow_html {
        let esc_label = xml_escape(label);
        let esc_badge = xml_escape(badge);
        let esc_url = xml_escape(url);
        let sep = if esc_label.is_empty() { "" } else { " " };
        format!(
            "<p><b>{verb}</b>{sep}{esc_label}{esc_badge}<br/><a href=\"{esc_url}\">{esc_url}</a></p>"
        )
    } else if label.is_empty() && badge.is_empty() {
        format!("{verb} {url}")
    } else {
        format!("{verb} {label}{badge} {url}")
    }
}

fn xml_escape(raw: &str) -> String {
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

pub(super) fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

pub(super) fn truncate_label_with_ellipsis(s: &str, max_chars: usize) -> String {
    let total = s.chars().count();
    if max_chars >= total {
        return s.to_owned();
    }
    if max_chars <= 3 {
        return s.chars().take(max_chars).collect();
    }
    let mut out: String = s.chars().take(max_chars - 3).collect();
    out.push_str("...");
    out
}
