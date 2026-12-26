use emumble_core::error::EmumbleError;
use emumble_core::events::{ChatTarget, MumbleServerConfig};

use super::{html_sanitized_message, plain_sanitized_message, simulate_murmur_plain_filter};
use crate::discovery::markup::{
    DEFAULT_VDO_HOSTS, format_announcement, format_stop_announcement, parse_vdo_messages,
    parse_vdo_url,
};
use crate::discovery::{AnnouncementInput, DiscoveryOp};
use crate::protocol::sanitize::PasswordMode;

#[test]
fn round_trip_murmur_plain_and_html_modes() {
    let input = AnnouncementInput {
        stream_id: "stream_abc1",
        room_id: Some("room-42"),
        label: "Main Monitor & IDE",
        quality_summary: "1080p 60fps",
        has_audio: true,
        password_mode: &PasswordMode::Default,
        include_password_in_invite: false,
    };

    // 1. allow_html = false: plain text survives Murmur HTMLFilter::filter (.simplified())
    let plain_cfg = MumbleServerConfig {
        allow_html: false,
        ..MumbleServerConfig::default()
    };
    let plain_out = format_announcement(&input, &plain_cfg).expect("plain format");
    assert!(!plain_out.contains("<p>"));
    assert!(!plain_out.contains("<a "));
    let filtered = simulate_murmur_plain_filter(&plain_out);
    let plain_msg = plain_sanitized_message(
        Some(2),
        ChatTarget {
            channels: vec![5],
            ..ChatTarget::default()
        },
        &filtered,
    );
    let parsed_plain = parse_vdo_messages(&plain_msg);
    assert_eq!(parsed_plain.len(), 1);
    assert_eq!(parsed_plain[0].op, DiscoveryOp::Start);
    assert_eq!(parsed_plain[0].stream_id, "stream_abc1");
    assert_eq!(
        parsed_plain[0].room_id.as_ref().map(|r| r.as_str()),
        Some("room-42")
    );
    assert_eq!(parsed_plain[0].label, "Main Monitor & IDE");
    assert_eq!(parsed_plain[0].quality_summary, "1080p 60fps");
    assert!(parsed_plain[0].has_audio);
    assert!(!parsed_plain[0].password_protected);
    assert_eq!(parsed_plain[0].password_mode, Some(PasswordMode::Default));

    // 2. allow_html = true: XML-escaped &amp; in href and anchor text, deduplicated to 1 link
    let html_cfg = MumbleServerConfig {
        allow_html: true,
        ..MumbleServerConfig::default()
    };
    let html_out = format_announcement(&input, &html_cfg).expect("html format");
    assert!(html_out.contains("&amp;room=room-42"));
    assert!(html_out.contains("<a href=\"https://vdo.ninja/"));
    let html_msg = html_sanitized_message(
        Some(2),
        ChatTarget {
            channels: vec![5],
            ..ChatTarget::default()
        },
        &html_out,
    );
    let parsed_html = parse_vdo_messages(&html_msg);
    assert_eq!(parsed_html.len(), 1);
    assert_eq!(parsed_html[0].stream_id, "stream_abc1");
    assert_eq!(parsed_html[0].label, "Main Monitor & IDE");

    // 3. Even if allow_html = true HTML is run through Murmur plain HTMLFilter, URL survives!
    let downgraded = simulate_murmur_plain_filter(&html_out);
    let downgraded_msg = plain_sanitized_message(Some(2), ChatTarget::default(), &downgraded);
    assert_eq!(parse_vdo_messages(&downgraded_msg).len(), 1);

    // 4. Stop announcement round-trips with op=stop
    let stop_out = format_stop_announcement(
        "stream_abc1",
        Some("room-42"),
        "Main Monitor & IDE",
        &html_cfg,
    )
    .expect("stop format");
    let stop_msg = html_sanitized_message(Some(2), ChatTarget::default(), &stop_out);
    let parsed_stop = parse_vdo_messages(&stop_msg);
    assert_eq!(parsed_stop.len(), 1);
    assert_eq!(parsed_stop[0].op, DiscoveryOp::Stop);
    assert_eq!(parsed_stop[0].stream_id, "stream_abc1");
}

#[test]
fn password_omission_invite_and_plain_vdo_urls() {
    let cfg = MumbleServerConfig::default();
    let secret = "SuperSecret99";

    // Secret omitted when include_password_in_invite == false
    let hidden_input = AnnouncementInput {
        stream_id: "locked_1",
        room_id: None,
        label: "Private Share",
        quality_summary: "720p",
        has_audio: false,
        password_mode: &PasswordMode::Custom(secret.to_owned()),
        include_password_in_invite: false,
    };
    let hidden_msg_text = format_announcement(&hidden_input, &cfg).expect("hidden format");
    assert!(!hidden_msg_text.contains(secret));
    assert!(!hidden_msg_text.contains("&password="));
    let parsed_hidden = parse_vdo_messages(&plain_sanitized_message(
        Some(1),
        ChatTarget::default(),
        &hidden_msg_text,
    ));
    assert_eq!(parsed_hidden.len(), 1);
    assert!(parsed_hidden[0].password_protected);
    assert!(!parsed_hidden[0].unlocked);
    assert_eq!(parsed_hidden[0].password_mode, None);

    // Secret included when include_password_in_invite == true
    let invite_input = AnnouncementInput {
        include_password_in_invite: true,
        ..hidden_input
    };
    let invite_text = format_announcement(&invite_input, &cfg).expect("invite format");
    assert!(invite_text.contains("&password=SuperSecret99"));
    let parsed_invite = parse_vdo_messages(&plain_sanitized_message(
        Some(1),
        ChatTarget::default(),
        &invite_text,
    ));
    assert!(parsed_invite[0].password_protected);
    assert!(parsed_invite[0].unlocked);
    assert_eq!(
        parsed_invite[0].password_mode,
        Some(PasswordMode::Custom(secret.to_owned()))
    );

    // Disabled password emits &password=false and np=1
    let np_input = AnnouncementInput {
        password_mode: &PasswordMode::Disabled,
        include_password_in_invite: false,
        ..hidden_input
    };
    let np_text = format_announcement(&np_input, &cfg).expect("np format");
    assert!(np_text.contains("&password=false"));
    assert!(np_text.contains("np=1"));
    let parsed_np = parse_vdo_messages(&plain_sanitized_message(
        Some(1),
        ChatTarget::default(),
        &np_text,
    ));
    assert!(!parsed_np[0].password_protected);
    assert_eq!(parsed_np[0].password_mode, Some(PasswordMode::Disabled));

    // Manually pasted plain VDO.ninja URLs
    let plain_custom = parse_vdo_url(
        "https://www.vdo.ninja/?view=cam9&room=studio&password=abc&label=Cam%209&codec=vp8&bitrate=3500&audio=1",
        DEFAULT_VDO_HOSTS,
    )
    .expect("plain custom");
    assert_eq!(plain_custom.stream_id, "cam9");
    assert_eq!(plain_custom.label, "Cam 9");
    assert_eq!(plain_custom.quality_summary, "VP8 3500 kbps");
    assert!(plain_custom.has_audio);
    assert_eq!(
        plain_custom.password_mode,
        Some(PasswordMode::Custom("abc".to_owned()))
    );

    for disabled_val in ["false", "0", "off", "FALSE"] {
        let link = parse_vdo_url(
            &format!("https://vdo.ninja/?view=cam10&password={disabled_val}"),
            DEFAULT_VDO_HOSTS,
        )
        .expect("disabled plain url");
        assert_eq!(link.password_mode, Some(PasswordMode::Disabled));
    }

    // Invalid hosts/tokens/mismatched sid rejected
    assert!(parse_vdo_url("https://evil.example/?view=cam1", DEFAULT_VDO_HOSTS).is_none());
    assert!(parse_vdo_url("https://vdo.ninja/?view=bad/id", DEFAULT_VDO_HOSTS).is_none());
    assert!(
        parse_vdo_url(
            "https://vdo.ninja/?view=ok&room=bad%20room",
            DEFAULT_VDO_HOSTS
        )
        .is_none()
    );
    assert!(
        parse_vdo_url(
            "https://vdo.ninja/?view=ok#emumble=v1;op=stop;sid=other",
            DEFAULT_VDO_HOSTS
        )
        .is_none()
    );
}

#[test]
fn message_length_truncation_and_minimal_url_guard() {
    let input = AnnouncementInput {
        stream_id: "sid123",
        room_id: None,
        label: "Very Long Screen Share Title For Truncation Testing",
        quality_summary: "1440p 60fps",
        has_audio: true,
        password_mode: &PasswordMode::Default,
        include_password_in_invite: false,
    };
    let full_cfg = MumbleServerConfig::default();
    let full = format_announcement(&input, &full_cfg).expect("unbounded");

    let tight_limit = full.len() - 12;
    let tight_cfg = MumbleServerConfig {
        allow_html: false,
        message_length: Some(tight_limit as u32),
        ..MumbleServerConfig::default()
    };
    let truncated = format_announcement(&input, &tight_cfg).expect("truncated fits");
    assert!(truncated.len() <= tight_limit);
    let parsed = parse_vdo_messages(&plain_sanitized_message(
        Some(1),
        ChatTarget::default(),
        &truncated,
    ));
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].stream_id, "sid123");

    let impossible_cfg = MumbleServerConfig {
        allow_html: false,
        message_length: Some(40),
        ..MumbleServerConfig::default()
    };
    let err = format_announcement(&input, &impossible_cfg).expect_err("too small for URL");
    assert!(matches!(err, EmumbleError::Vdo(_)));
}
