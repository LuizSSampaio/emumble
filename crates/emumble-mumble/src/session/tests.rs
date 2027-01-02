//! Unit tests for session state mirror, permissions, `SuggestConfig`, and event translation.

use std::collections::BTreeMap;
use std::net::IpAddr;

use bytes::Bytes;
use emumble_core::error::EmumbleError;
use emumble_core::events::{
    AppEvent, ChannelCreateSpec, ChannelEditSpec, MumbleBanEntry, RichTextBlockKind,
};
use mumble_client_protocol::framing::{Frame, MessageType};
use mumble_client_protocol::version::MumbleVersion;
use mumble_client_protocol::{
    Ban, Channel, Event, PacketTap, PermissionDenied, RegisteredUser, ServerInfo, ServerState,
    TapDirection, TappedFrame, TextMessage, TextTarget, User, proto,
};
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

#[test]
fn mirror_permissions_update_flush_merge_and_channel_update_sanitization() {
    let mut mirror = ServerStateMirror::new();
    mirror.apply_server_config(proto::ServerConfig {
        allow_html: Some(true),
        ..Default::default()
    });

    let mapped = mirror.apply_channel_updated(&Channel {
        id: 7,
        parent: Some(0),
        name: "Lobby".to_owned(),
        description: Some("<b>Hi</b><script>x()</script>".to_owned()),
        is_enter_restricted: false,
        can_enter: Some(true),
        ..Default::default()
    });
    assert_eq!(mapped.description_html.as_deref(), Some("<b>Hi</b>"));
    assert!(mirror.raw_state().channels.contains_key(&7));

    let mut seed = BTreeMap::new();
    seed.insert(7, 0b101_u32);
    seed.insert(8, 0b010_u32);
    assert_eq!(
        mirror.apply_permissions_update(None, true, Some(&seed)),
        vec![(7, 0b101), (8, 0b010)]
    );
    assert_eq!(
        mirror.apply_permissions_update(Some(8), false, None),
        vec![(8, 0b010)]
    );
    assert_eq!(
        mirror.apply_permissions_update(Some(9), false, None),
        vec![(9, 0)]
    );
    assert_eq!(mirror.permissions_for(9), Some(0));

    let mut latest = BTreeMap::new();
    latest.insert(10, 0x1_u32);
    latest.insert(11, 0x2_u32);
    assert_eq!(
        mirror.apply_permissions_update(Some(11), true, Some(&latest)),
        vec![(11, 0x2)]
    );
    assert_eq!(mirror.permissions_for(7), None);
    assert_eq!(mirror.permissions_for(11), Some(0x2));

    assert!(mirror.apply_permissions_update(None, true, None).is_empty());
    assert_eq!(mirror.permissions_for(10), None);

    let info_cfg = mirror.apply_server_info(&ServerInfo {
        allow_html: Some(false),
        welcome_text: Some("<b>x</b>".to_owned()),
        ..Default::default()
    });
    assert_eq!(
        info_cfg.welcome_text_html.as_deref(),
        Some("&lt;b&gt;x&lt;/b&gt;")
    );
}

#[test]
fn event_translator_syncs_state_and_sanitizes_messages() {
    let mut state = ServerState {
        session: Some(10),
        ..Default::default()
    };
    state.server.allow_html = Some(true);
    state.server.welcome_text = Some("<p>Hi</p><script>evil()</script>".to_owned());
    state.permissions.insert(0, TRAVERSE | ENTER);

    let mut translator = EventTranslator::new();
    let synced = translator.sync_from_server_state(&state);
    let AppEvent::ServerSynced(snapshot) = synced else {
        panic!("expected ServerSynced");
    };
    assert_eq!(snapshot.own_session, 10);
    assert_eq!(
        snapshot.config.welcome_text_html.as_deref(),
        Some("<p>Hi</p>")
    );

    let ch_events = translator.translate_event_with_permissions(
        Event::ChannelUpdated(Channel {
            id: 2,
            parent: Some(0),
            name: "Lobby".to_owned(),
            description: Some("<p>Room <img src=x onerror=y></p>".to_owned()),
            is_enter_restricted: true,
            can_enter: Some(false),
            ..Default::default()
        }),
        None,
    );
    let AppEvent::ChannelUpdated(ch) = &ch_events[0] else {
        panic!("expected ChannelUpdated");
    };
    assert_eq!(ch.description_html.as_deref(), Some("<p>Room </p>"));
    assert!(!ch.can_enter);

    let txt_events = translator.translate_event_with_permissions(
        Event::TextMessage(TextMessage {
            actor: Some(11),
            sender: None,
            target: TextTarget::channel(2),
            message: "<b>Hi</b><script>xss()</script>".to_owned(),
        }),
        None,
    );
    let AppEvent::TextMessageReceived(txt) = &txt_events[0] else {
        panic!("expected TextMessageReceived");
    };
    assert_eq!(txt.html, "<b>Hi</b>");
    assert_eq!(txt.spans[0].kind, RichTextBlockKind::Paragraph);
    assert!(txt.spans[0].spans[0].style.bold);

    let mut perms = BTreeMap::new();
    perms.insert(2, ENTER | SPEAK | TEXT_MESSAGE);
    let perm_events = translator.translate_event_with_permissions(
        Event::PermissionsUpdated {
            channel_id: Some(2),
            flush: false,
        },
        Some(&perms),
    );
    assert_eq!(
        perm_events,
        vec![AppEvent::PermissionsUpdated {
            channel_id: 2,
            permissions: ENTER | SPEAK | TEXT_MESSAGE,
        }]
    );

    let removed = translator.translate_event_with_permissions(
        Event::UserRemoved {
            user: User {
                session: 42,
                name: "bob".to_owned(),
                ..Default::default()
            },
            actor: Some(1),
            reason: Some("bye".to_owned()),
            ban: false,
        },
        None,
    );
    assert_eq!(
        removed,
        vec![AppEvent::UserRemoved {
            session: 42,
            actor: Some(1),
            reason: Some("bye".to_owned()),
            ban: false,
        }]
    );
    assert_eq!(translator.drain_removed_sessions(), vec![42]);
    assert!(translator.drain_removed_sessions().is_empty());

    let denied_events = translator.translate_event_with_permissions(
        Event::PermissionDenied(PermissionDenied::from(proto::PermissionDenied {
            r#type: Some(1),
            permission: Some(KICK),
            channel_id: Some(0),
            session: Some(42),
            reason: Some("no kick".to_owned()),
            name: None,
        })),
        None,
    );
    let AppEvent::PermissionDenied(denied) = &denied_events[0] else {
        panic!("expected PermissionDenied");
    };
    assert_eq!(denied.deny_type, "Permission");
    assert_eq!(denied.permission, Some(KICK));

    let stats_events = translator.translate_event_with_permissions(
        Event::UserStats(Box::new(proto::UserStats {
            session: Some(11),
            certificates: vec![b"cert-der".to_vec()],
            strong_certificate: Some(true),
            address: Some(vec![192, 0, 2, 5]),
            udp_packets: Some(10),
            tcp_packets: Some(2),
            from_server: Some(proto::user_stats::Stats {
                good: Some(50),
                ..Default::default()
            }),
            ..Default::default()
        })),
        None,
    );
    let AppEvent::UserStatsReceived(stats) = &stats_events[0] else {
        panic!("expected UserStatsReceived");
    };
    assert_eq!(stats.address_display.as_deref(), Some("192.0.2.5"));
    assert_eq!(stats.certificates_sha1[0].len(), 40);
    assert_eq!(stats.udp_packets_from_server, Some(50));

    let ul_events = translator.translate_event_with_permissions(
        Event::UserList(vec![RegisteredUser {
            user_id: 3,
            name: Some("carol".to_owned()),
            last_seen: None,
            last_channel: Some(2),
        }]),
        None,
    );
    assert!(matches!(ul_events[0], AppEvent::UserListReceived(_)));

    let bl_events = translator.translate_event_with_permissions(
        Event::BanList(vec![Ban {
            address: IpAddr::V4([203, 0, 113, 1].into()),
            mask: 32,
            name: Some("eve".to_owned()),
            hash: None,
            reason: Some("spam".to_owned()),
            start: None,
            duration: 300,
        }]),
        None,
    );
    assert!(matches!(bl_events[0], AppEvent::BanListReceived(_)));

    assert!(
        translator
            .translate_event_with_permissions(Event::UdpTunnel(Bytes::new()), None)
            .is_empty()
    );
}
