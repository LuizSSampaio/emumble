//! Unit tests for Murmur-safe VDO.ninja `TextMessage` discovery and lifecycle state.

mod coordinator_tests;
mod edge_cases_tests;
mod markup_tests;
mod parse_edge_tests;
mod switch_and_password_tests;

use emumble_core::events::{
    ChatTarget, MumbleServerConfig, MumbleServerSnapshot, MumbleUser, RichTextBlock,
    RichTextBlockKind, RichTextSpan, RichTextStyle, SanitizedTextMessage,
};

use crate::discovery::AnnouncementInput;
use crate::discovery::markup::format_announcement;
use crate::protocol::sanitize::PasswordMode;

/// Simulates Murmur `HTMLFilter::filter` when `allow_html = false`:
/// strips all tags/attributes and collapses whitespace like `QString::simplified()`.
pub(super) fn simulate_murmur_plain_filter(raw: &str) -> String {
    let mut text_only = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text_only.push(ch),
            _ => {}
        }
    }
    let decoded = text_only
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Builds a `SanitizedTextMessage` simulating plain-text spans (`allow_html = false`).
pub(super) fn plain_sanitized_message(
    actor_session: Option<u32>,
    target: ChatTarget,
    text: &str,
) -> SanitizedTextMessage {
    SanitizedTextMessage {
        actor_session,
        target,
        html: text.replace('&', "&amp;"),
        spans: vec![RichTextBlock {
            kind: RichTextBlockKind::Paragraph,
            spans: vec![RichTextSpan {
                text: text.to_owned(),
                style: RichTextStyle::default(),
                link_href: None,
            }],
        }],
    }
}

/// Builds a `SanitizedTextMessage` simulating `ammonia` + `<a href>` parsing (`allow_html = true`).
pub(super) fn html_sanitized_message(
    actor_session: Option<u32>,
    target: ChatTarget,
    html: &str,
) -> SanitizedTextMessage {
    let mut link_href = None;
    if let Some(start) = html.find("href=\"") {
        let rest = &html[start + 6..];
        if let Some(end) = rest.find('"') {
            link_href = Some(rest[..end].replace("&amp;", "&"));
        }
    }
    let mut spans = vec![RichTextSpan {
        text: simulate_murmur_plain_filter(html),
        style: RichTextStyle::default(),
        link_href: None,
    }];
    if let Some(href) = link_href {
        spans.push(RichTextSpan {
            text: href.clone(),
            style: RichTextStyle::default(),
            link_href: Some(href),
        });
    }
    SanitizedTextMessage {
        actor_session,
        target,
        html: html.to_owned(),
        spans: vec![RichTextBlock {
            kind: RichTextBlockKind::Paragraph,
            spans,
        }],
    }
}

pub(super) fn make_user(session: u32, name: &str, channel_id: u32) -> MumbleUser {
    MumbleUser {
        session,
        user_id: Some(session),
        name: name.to_owned(),
        channel_id,
        self_mute: false,
        self_deaf: false,
        mute: false,
        deaf: false,
        suppress: false,
        priority_speaker: false,
        recording: false,
        comment_html: None,
        comment_spans: Vec::new(),
        cert_hash: None,
    }
}

pub(super) fn sample_snapshot(own_ch: u32, peer_ch: u32) -> MumbleServerSnapshot {
    MumbleServerSnapshot {
        own_session: 1,
        config: MumbleServerConfig {
            allow_html: false,
            ..MumbleServerConfig::default()
        },
        channels: Vec::new(),
        users: vec![
            make_user(1, "alice", own_ch),
            make_user(2, "bob", peer_ch),
            make_user(3, "eve", peer_ch),
        ],
        permissions: Vec::new(),
    }
}

pub(super) fn announce_text(stream_id: &str, pw_mode: &PasswordMode, include_pw: bool) -> String {
    format_announcement(
        &AnnouncementInput {
            stream_id,
            room_id: Some("room1"),
            label: "Bob Share",
            quality_summary: "1080p",
            has_audio: true,
            password_mode: pw_mode,
            include_password_in_invite: include_pw,
        },
        &MumbleServerConfig::default(),
    )
    .expect("format")
}
