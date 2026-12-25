use std::collections::BTreeMap;
use std::net::IpAddr;

use bytes::Bytes;
use emumble_core::events::{AppEvent, RichTextBlockKind};
use mumble_client_protocol::{
    Ban, Channel, Event, PermissionDenied, RegisteredUser, ServerState, TextMessage, TextTarget,
    User, proto,
};

use crate::session::EventTranslator;
use crate::session::permissions::{ENTER, KICK, SPEAK, TEXT_MESSAGE, TRAVERSE};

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
