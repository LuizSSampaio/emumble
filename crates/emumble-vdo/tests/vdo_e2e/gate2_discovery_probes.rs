use emumble_core::events::{
    ChatTarget, MumbleServerConfig, MumbleServerSnapshot, MumbleUser, RichTextBlock,
    RichTextBlockKind, RichTextSpan, RichTextStyle, SanitizedTextMessage,
};
use emumble_vdo::discovery::markup::{format_announcement, parse_vdo_messages};
use emumble_vdo::discovery::{AnnouncementInput, ChannelStreamLifecycle, DiscoveryOp};
use emumble_vdo::protocol::sanitize::PasswordMode;

fn plain_msg(actor: u32, ch: u32, text: &str) -> SanitizedTextMessage {
    SanitizedTextMessage {
        actor_session: Some(actor),
        target: ChatTarget {
            channels: vec![ch],
            ..ChatTarget::default()
        },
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

fn make_user(session: u32, name: &str, ch: u32) -> MumbleUser {
    MumbleUser {
        session,
        user_id: Some(session),
        name: name.to_owned(),
        channel_id: ch,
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

#[test]
fn regression_invite_roundtrip_literal_false_zero_off_passwords() {
    let cfg = MumbleServerConfig::default();
    for literal in ["false", "0", "off"] {
        let mode = PasswordMode::from_parts(Some(literal), false).unwrap();
        let out = format_announcement(
            &AnnouncementInput {
                stream_id: "lit_sid",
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
        let parsed = parse_vdo_messages(&plain_msg(1, 10, &out));
        assert_eq!(parsed.len(), 1);
        assert!(
            parsed[0].password_protected,
            "literal '{literal}' invite lost password_protected=true: {out}"
        );
        assert_eq!(
            parsed[0].password_mode,
            Some(PasswordMode::Custom(literal.to_owned())),
            "literal '{literal}' invite downgraded to Disabled: {out}"
        );
    }
}

#[test]
fn regression_cross_session_stream_id_hijack_and_stop_spoof() {
    let mut lc = ChannelStreamLifecycle::new();
    lc.apply_snapshot(&MumbleServerSnapshot {
        own_session: 1,
        config: MumbleServerConfig::default(),
        channels: Vec::new(),
        users: vec![
            make_user(1, "alice", 10),
            make_user(2, "bob", 10),
            make_user(3, "eve", 20),
        ],
        permissions: Vec::new(),
    });

    let bob_start = format_announcement(
        &AnnouncementInput {
            stream_id: "bob_cam",
            room_id: Some("r1"),
            label: "Bob Cam",
            quality_summary: "1080p",
            has_audio: false,
            password_mode: &PasswordMode::Default,
            include_password_in_invite: false,
        },
        &MumbleServerConfig::default(),
    )
    .unwrap();
    lc.handle_text_message(&plain_msg(2, 10, &bob_start));
    assert_eq!(lc.get_stream("bob_cam").unwrap().publisher_session, Some(2));

    // Eve (session 3 in channel 20) re-announces the same stream_id "bob_cam"
    let eve_hijack = "Watch https://vdo.ninja/?view=bob_cam#emumble=v1;op=start;sid=bob_cam;lbl=Hijacked;q=;a=0;pw=0;np=0";
    lc.handle_text_message(&plain_msg(3, 20, eve_hijack));

    let entry = lc.get_stream("bob_cam").expect("bob_cam must remain");
    assert_eq!(
        entry.publisher_session,
        Some(2),
        "Eve hijacked publisher_session"
    );
    assert_eq!(entry.channel_id, 10, "Eve moved Bob's stream to channel 20");
    assert_eq!(entry.label, "Bob Cam", "Eve overwrote Bob's label");

    // Eve sends op=stop for bob_cam; must still be rejected
    let eve_stop = "https://vdo.ninja/?view=bob_cam#emumble=v1;op=stop;sid=bob_cam;lbl=Hijacked;q=;a=0;pw=0;np=0";
    lc.handle_text_message(&plain_msg(3, 20, eve_stop));
    assert!(
        lc.get_stream("bob_cam").is_some(),
        "Eve stopped Bob's stream via hijack"
    );
}

#[test]
fn regression_plain_url_before_exclamation_in_chat() {
    let parsed = parse_vdo_messages(&plain_msg(
        2,
        10,
        "Hey check out https://vdo.ninja/?view=cam_exclam! Cool right?",
    ));
    assert_eq!(parsed.len(), 1, "failed to parse URL before '!'");
    assert_eq!(parsed[0].stream_id, "cam_exclam");
    assert_eq!(parsed[0].op, DiscoveryOp::Start);
}
