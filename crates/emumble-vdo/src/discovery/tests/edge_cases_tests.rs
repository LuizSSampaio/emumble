use emumble_core::events::{ChatTarget, MumbleServerConfig};

use super::{announce_text, html_sanitized_message, plain_sanitized_message, sample_snapshot};
use crate::discovery::coordinator::ChannelStreamLifecycle;
use crate::discovery::markup::{format_announcement, parse_vdo_messages_with_hosts};
use crate::discovery::{AnnouncementInput, LifecycleAction};
use crate::protocol::sanitize::PasswordMode;

#[test]
fn html_escape_utf8_truncation_and_custom_hosts() {
    let input = AnnouncementInput {
        stream_id: "utf8_sid",
        room_id: None,
        label: "<Café & \"Studio\"> 日本語モニター画面共有テスト",
        quality_summary: "1080p",
        has_audio: false,
        password_mode: &PasswordMode::Default,
        include_password_in_invite: false,
    };

    let html_full = format_announcement(
        &input,
        &MumbleServerConfig {
            allow_html: true,
            ..MumbleServerConfig::default()
        },
    )
    .expect("utf8 html full");
    let limit = 270usize;
    assert!(html_full.len() > limit);

    let html_cfg = MumbleServerConfig {
        allow_html: true,
        message_length: Some(limit as u32),
        ..MumbleServerConfig::default()
    };
    let out = format_announcement(&input, &html_cfg).expect("utf8 html truncation");
    assert!(out.len() <= limit);
    assert!(out.contains("&lt;Caf"), "out={out}");
    let parsed = crate::discovery::markup::parse_vdo_messages(&html_sanitized_message(
        Some(1),
        ChatTarget::default(),
        &out,
    ));
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].stream_id, "utf8_sid");
    assert!(parsed[0].label.starts_with("<Café"));

    let custom_msg = plain_sanitized_message(
        Some(2),
        ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        "Watch https://vdo.internal.lan/?view=lan_1&room=dev",
    );
    assert!(crate::discovery::markup::parse_vdo_messages(&custom_msg).is_empty());
    let custom_parsed = parse_vdo_messages_with_hosts(&custom_msg, &["vdo.internal.lan"]);
    assert_eq!(custom_parsed.len(), 1);
    assert_eq!(custom_parsed[0].stream_id, "lan_1");
}

#[test]
fn gain_mute_and_local_echo_ownership() {
    let mut lc = ChannelStreamLifecycle::new();
    lc.apply_snapshot(&sample_snapshot(10, 10));

    let body = announce_text("alice_echo", &PasswordMode::Default, false);
    lc.handle_text_message(&plain_sanitized_message(
        Some(1),
        ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        &body,
    ));
    let stream = lc.get_stream("alice_echo").unwrap();
    assert!(stream.local_owned);
    assert_eq!(stream.audio_gain_millis, 1000);
    assert!(!stream.audio_muted);

    assert_eq!(
        lc.set_stream_gain_millis("alice_echo", 750),
        vec![LifecycleAction::EmitDiscoveredChannels(vec![10])]
    );
    assert_eq!(
        lc.set_stream_muted("alice_echo", true),
        vec![LifecycleAction::EmitDiscoveredChannels(vec![10])]
    );
    let dto = &lc.streams_for_channel(10)[0];
    assert_eq!(dto.audio_gain_millis, 750);
    assert!(dto.audio_muted);
}

#[test]
fn gate2_discovery_unit_regressions() {
    // Literal "false"/"0"/"off" custom passwords preserve Custom mode when pw=1;np=0
    let cfg = MumbleServerConfig::default();
    for literal in ["false", "0", "off"] {
        let mode = PasswordMode::from_parts(Some(literal), false).unwrap();
        let out = format_announcement(
            &AnnouncementInput {
                stream_id: "lit_pw",
                room_id: None,
                label: "Literal PW",
                quality_summary: "720p",
                has_audio: false,
                password_mode: &mode,
                include_password_in_invite: true,
            },
            &cfg,
        )
        .unwrap();
        let parsed = crate::discovery::markup::parse_vdo_messages(&plain_sanitized_message(
            Some(1),
            ChatTarget::default(),
            &out,
        ));
        assert_eq!(parsed.len(), 1);
        assert!(parsed[0].password_protected);
        assert_eq!(
            parsed[0].password_mode,
            Some(PasswordMode::Custom(literal.to_owned()))
        );
    }

    // Trailing '!' stripped from plain URL in chat
    let exclam = crate::discovery::markup::parse_vdo_messages(&plain_sanitized_message(
        Some(2),
        ChatTarget::default(),
        "Check https://vdo.ninja/?view=cam_exclam! Nice!",
    ));
    assert_eq!(exclam.len(), 1);
    assert_eq!(exclam[0].stream_id, "cam_exclam");

    // allow_html=true with tight 180-byte limit falls back cleanly to plain URL/text
    let html_180 = format_announcement(
        &AnnouncementInput {
            stream_id: "tight_sid",
            room_id: Some("room_1"),
            label: "Long Label",
            quality_summary: "1080p",
            has_audio: true,
            password_mode: &PasswordMode::Default,
            include_password_in_invite: false,
        },
        &MumbleServerConfig {
            allow_html: true,
            message_length: Some(180),
            ..MumbleServerConfig::default()
        },
    )
    .expect("fits 180 bytes via plain fallback");
    assert!(html_180.len() <= 180);

    // Cross-session stream_id hijack attempt is ignored
    let mut lc = ChannelStreamLifecycle::new();
    lc.apply_snapshot(&sample_snapshot(10, 10));
    let bob_msg = announce_text("bob_cam", &PasswordMode::Default, false);
    lc.handle_text_message(&plain_sanitized_message(
        Some(2),
        ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        &bob_msg,
    ));
    lc.handle_text_message(&plain_sanitized_message(
        Some(3),
        ChatTarget {
            channels: vec![10],
            ..ChatTarget::default()
        },
        "https://vdo.ninja/?view=bob_cam#emumble=v1;op=start;sid=bob_cam;lbl=Hijack;q=;a=0;pw=0;np=0",
    ));
    assert_eq!(lc.get_stream("bob_cam").unwrap().publisher_session, Some(2));
    assert_eq!(lc.get_stream("bob_cam").unwrap().label, "Bob Share");
}
