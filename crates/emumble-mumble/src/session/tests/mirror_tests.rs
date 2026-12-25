use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, ChannelCreateSpec, ChannelEditSpec, MumbleBanEntry};
use mumble_client_protocol::framing::{Frame, MessageType};
use mumble_client_protocol::version::MumbleVersion;
use mumble_client_protocol::{PacketTap, ServerInfo, TapDirection, TappedFrame, proto};
use prost::Message as _;

use crate::session::mapping::parse_ban_entry;
use crate::session::permissions::{
    BAN, ENTER, KICK, LINK_CHANNEL, LISTEN, MAKE_CHANNEL, MAKE_TEMP_CHANNEL, MOVE, MUTE_DEAFEN,
    REGISTER, RESET_USER_CONTENT, SELF_REGISTER, SPEAK, TEXT_MESSAGE, TRAVERSE, WHISPER, WRITE,
    has_permission,
};
use crate::session::{EventTranslator, ServerStateMirror, SessionError, SessionPacketTap};

#[test]
fn acl_constants_and_has_permission() {
    let all = [
        WRITE,
        TRAVERSE,
        ENTER,
        SPEAK,
        MUTE_DEAFEN,
        MOVE,
        MAKE_CHANNEL,
        LINK_CHANNEL,
        WHISPER,
        TEXT_MESSAGE,
        MAKE_TEMP_CHANNEL,
        LISTEN,
        KICK,
        BAN,
        REGISTER,
        SELF_REGISTER,
        RESET_USER_CONTENT,
    ];
    let combined = all.iter().copied().fold(0u32, |acc, bit| acc | bit);
    for bit in all {
        assert!(has_permission(combined, bit));
        assert!(!has_permission(0, bit));
    }
    assert!(has_permission(ENTER | SPEAK | TRAVERSE, ENTER | SPEAK));
    assert!(!has_permission(ENTER | TRAVERSE, ENTER | SPEAK));
    assert!(!has_permission(combined, 0));
}

#[test]
fn server_sync_precedence_and_channel_remove_purge() {
    let mut mirror = ServerStateMirror::new();
    mirror.apply_server_sync(&proto::ServerSync {
        session: Some(7),
        max_bandwidth: Some(72_000),
        welcome_text: Some("<b>Welcome</b><script>bad()</script>".to_owned()),
        permissions: Some(u64::from(TRAVERSE | ENTER | SPEAK)),
    });
    assert_eq!(mirror.own_session(), Some(7));
    assert_eq!(mirror.permissions_for(0), Some(TRAVERSE | ENTER | SPEAK));

    let cfg = mirror.apply_server_config(proto::ServerConfig {
        max_bandwidth: Some(96_000),
        welcome_text: Some("SHOULD NOT OVERWRITE".to_owned()),
        allow_html: Some(true),
        message_length: Some(2500),
        image_message_length: Some(65536),
        max_users: Some(100),
        recording_allowed: Some(false),
    });
    assert_eq!(cfg.max_bandwidth, Some(96_000));
    assert!(cfg.allow_html);
    assert_eq!(cfg.message_length, Some(2500));
    assert_eq!(cfg.image_message_length, Some(65536));
    assert_eq!(cfg.max_users, Some(100));
    assert!(!cfg.recording_allowed);
    assert_eq!(cfg.welcome_text_html.as_deref(), Some("<b>Welcome</b>"));

    let info_cfg = mirror.apply_server_info(&ServerInfo {
        max_bandwidth: Some(128_000),
        welcome_text: Some("ALSO IGNORED".to_owned()),
        allow_html: Some(false),
        ..Default::default()
    });
    assert!(!info_cfg.allow_html);
    assert_eq!(
        info_cfg.welcome_text_html.as_deref(),
        Some("&lt;b&gt;Welcome&lt;/b&gt;&lt;script&gt;bad()&lt;/script&gt;")
    );

    mirror.apply_channel_state(proto::ChannelState {
        channel_id: Some(4),
        parent: Some(0),
        name: Some("Ops".to_owned()),
        ..Default::default()
    });
    mirror.apply_permission_query(&proto::PermissionQuery {
        channel_id: Some(4),
        permissions: Some(ENTER | SPEAK),
        flush: None,
    });
    assert_eq!(mirror.permissions_for(4), Some(ENTER | SPEAK));
    assert!(mirror.apply_channel_remove(4));
    assert_eq!(mirror.permissions_for(4), None);
}

#[test]
fn suggest_config_decode_and_packet_tap() {
    let tap = SessionPacketTap::new();
    assert!(tap.enabled());

    let msg = proto::SuggestConfig {
        version_v1: None,
        version_v2: Some(MumbleVersion::new(1, 5, 634).to_v2()),
        positional: Some(true),
        push_to_talk: Some(false),
    };
    let frame = Frame::from_message(MessageType::SuggestConfig, &msg);
    tap.on_frame(TappedFrame {
        direction: TapDirection::Received,
        kind: frame.kind,
        size: frame.payload.len(),
        plugin_data: None,
        pacing: None,
    });
    assert_eq!(tap.suggest_config_frames_seen(), 1);

    let mut translator = EventTranslator::new();
    let events = translator
        .translate_suggest_config_bytes(&frame.payload)
        .expect("decode SuggestConfig");
    assert_eq!(events.len(), 1);
    let AppEvent::ServerConfigUpdated(cfg) = &events[0] else {
        panic!("expected ServerConfigUpdated");
    };
    assert_eq!(
        cfg.suggest_version,
        Some(MumbleVersion::new(1, 5, 634).to_v1())
    );
    assert_eq!(cfg.suggest_positional, Some(true));
    assert_eq!(cfg.suggest_push_to_talk, Some(false));
}

#[test]
fn session_error_and_ban_validation() {
    let err = SessionError::MessageTooLong {
        limit: 10,
        actual: 12,
    };
    let core_err: EmumbleError = err.into();
    assert!(matches!(core_err, EmumbleError::Protocol(_)));

    let parsed = parse_ban_entry(&MumbleBanEntry {
        address_cidr: "198.51.100.7/24".to_owned(),
        mask_bits: 24,
        name: Some("spammer".to_owned()),
        hash: None,
        reason: Some("spam".to_owned()),
        start: None,
        duration_secs: Some(60),
    })
    .expect("valid v4 ban");
    assert_eq!(parsed.mask, 24);
    assert_eq!(parsed.duration, 60);

    let bad_mask = parse_ban_entry(&MumbleBanEntry {
        address_cidr: "198.51.100.7".to_owned(),
        mask_bits: 64,
        name: None,
        hash: None,
        reason: None,
        start: None,
        duration_secs: None,
    });
    assert!(bad_mask.is_err());

    let _create = ChannelCreateSpec {
        parent_id: 0,
        name: "Test".to_owned(),
        description: None,
        temporary: false,
        position: 0,
        max_users: None,
    };
    let _edit = ChannelEditSpec {
        channel_id: 1,
        name: None,
        description: None,
        position: None,
        max_users: None,
        links_add: vec![],
        links_remove: vec![],
    };
    let raw = proto::SuggestConfig {
        version_v1: Some(0x0001_0500),
        version_v2: None,
        positional: Some(false),
        push_to_talk: Some(true),
    }
    .encode_to_vec();
    assert!(crate::session::decode_suggest_config(&raw).is_ok());
}
