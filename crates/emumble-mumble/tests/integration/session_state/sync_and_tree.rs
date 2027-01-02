use std::sync::Arc;

use emumble_core::events::AppEvent;
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;

use crate::mock_server::{MockMumbleServer, connect_client};
use emumble_mumble::session::{
    ENTER, EventTranslator, KICK, SPEAK, SessionPacketTap, TEXT_MESSAGE, TRAVERSE, has_permission,
    query_permissions,
};

#[tokio::test]
async fn live_sync_config_precedence_channel_remove_and_user_remove() {
    let server = MockMumbleServer::start(None).await;
    let port = server.port;
    let tap = Arc::new(SessionPacketTap::new());
    let tap_trait: Arc<dyn mumble_client_protocol::PacketTap> = tap.clone();

    let server_task = tokio::spawn(async move {
        let mut conn = server.accept_tls().await.expect("accept tls");
        conn.complete_login_custom(
            vec![
                proto::ChannelState {
                    channel_id: Some(0),
                    name: Some("Root".to_owned()),
                    ..Default::default()
                },
                proto::ChannelState {
                    channel_id: Some(1),
                    parent: Some(0),
                    name: Some("Lobby".to_owned()),
                    description: Some("<p>Welcome</p><script>xss()</script>".to_owned()),
                    ..Default::default()
                },
            ],
            vec![
                proto::UserState {
                    session: Some(7),
                    name: Some("alice".to_owned()),
                    channel_id: Some(1),
                    ..Default::default()
                },
                proto::UserState {
                    session: Some(8),
                    name: Some("bob".to_owned()),
                    channel_id: Some(1),
                    ..Default::default()
                },
            ],
            proto::ServerSync {
                session: Some(7),
                max_bandwidth: Some(72_000),
                welcome_text: Some("<b>Sync Welcome</b><iframe src=evil>x</iframe>".to_owned()),
                permissions: Some(u64::from(TRAVERSE | ENTER | SPEAK)),
            },
            Some(proto::ServerConfig {
                max_bandwidth: Some(72_000),
                welcome_text: Some("Pre-sync config".to_owned()),
                allow_html: Some(true),
                message_length: Some(500),
                image_message_length: Some(4096),
                max_users: Some(64),
                recording_allowed: Some(true),
            }),
        )
        .await;

        // Post-sync ServerConfig must NOT clobber ServerSync.welcome_text_html.
        conn.send_msg(
            MessageType::ServerConfig,
            &proto::ServerConfig {
                max_bandwidth: Some(96_000),
                welcome_text: Some("Clobber Attempt".to_owned()),
                allow_html: Some(true),
                message_length: Some(120),
                image_message_length: Some(8192),
                max_users: Some(128),
                recording_allowed: Some(false),
            },
        )
        .await;

        // SuggestConfig arrives over the wire (counted by PacketTap).
        conn.send_msg(
            MessageType::SuggestConfig,
            &proto::SuggestConfig {
                version_v1: Some(0x0001_0500),
                version_v2: None,
                positional: Some(true),
                push_to_talk: Some(true),
            },
        )
        .await;

        conn.send_msg(
            MessageType::PermissionQuery,
            &proto::PermissionQuery {
                channel_id: Some(1),
                permissions: Some(ENTER | SPEAK | TEXT_MESSAGE),
                flush: None,
            },
        )
        .await;

        // Wait for client's follow-up PermissionQuery(99) before removing channel 1 so the
        // client processes PermissionsUpdated(1) first.
        let req = conn.recv_non_ping().await.expect("expected control frame");
        assert_eq!(req.kind, MessageType::PermissionQuery as u16);

        conn.send_msg(
            MessageType::ChannelRemove,
            &proto::ChannelRemove { channel_id: 1 },
        )
        .await;
        conn.send_msg(
            MessageType::UserRemove,
            &proto::UserRemove {
                session: 8,
                actor: Some(7),
                reason: Some("idle".to_owned()),
                ban: Some(false),
                ..Default::default()
            },
        )
        .await;
        conn.send_msg(
            MessageType::PermissionDenied,
            &proto::PermissionDenied {
                r#type: Some(1),
                permission: Some(KICK),
                channel_id: Some(0),
                session: Some(8),
                reason: Some("denied".to_owned()),
                name: None,
            },
        )
        .await;

        let _ = conn.recv_frame().await;
    });

    let mut client = connect_client(port, "alice", Some(tap_trait)).await;
    let mut translator = EventTranslator::from_handle(&client.handle);
    let synced = translator.sync_from_handle(&client.handle);

    let AppEvent::ServerSynced(snapshot) = synced else {
        panic!("expected ServerSynced");
    };
    assert_eq!(snapshot.own_session, 7);
    assert_eq!(
        snapshot.config.welcome_text_html.as_deref(),
        Some("<b>Sync Welcome</b>")
    );
    assert_eq!(snapshot.channels.len(), 2);
    assert_eq!(
        snapshot.channels[1].description_html.as_deref(),
        Some("<p>Welcome</p>")
    );
    assert!(has_permission(
        translator.mirror().permissions_for(0).expect("root perms"),
        TRAVERSE | ENTER | SPEAK
    ));

    let mut saw_server_config = false;
    let mut saw_perm_update = false;
    let mut saw_channel_remove = false;
    let mut saw_user_remove = false;
    let mut saw_perm_denied = false;

    while let Some(ev) = client.events.recv().await {
        for app_ev in translator.translate_event(ev, Some(&client.handle)) {
            match app_ev {
                AppEvent::ServerConfigUpdated(cfg) => {
                    saw_server_config = true;
                    assert_eq!(cfg.max_bandwidth, Some(96_000));
                    assert_eq!(cfg.message_length, Some(120));
                    assert!(!cfg.recording_allowed);
                    assert_eq!(
                        cfg.welcome_text_html.as_deref(),
                        Some("<b>Sync Welcome</b>")
                    );
                }
                AppEvent::PermissionsUpdated {
                    channel_id: 1,
                    permissions,
                } => {
                    saw_perm_update = true;
                    assert!(has_permission(permissions, TEXT_MESSAGE));
                    query_permissions(&client.handle, 99).expect("ack perm update");
                }
                AppEvent::ChannelRemoved { channel_id: 1 } => {
                    saw_channel_remove = true;
                    assert_eq!(translator.mirror().permissions_for(1), None);
                }
                AppEvent::UserRemoved {
                    session: 8,
                    reason,
                    ban: false,
                    ..
                } => {
                    saw_user_remove = true;
                    assert_eq!(reason.as_deref(), Some("idle"));
                    assert_eq!(translator.drain_removed_sessions(), vec![8]);
                }
                AppEvent::PermissionDenied(denied) => {
                    saw_perm_denied = true;
                    assert_eq!(denied.permission, Some(KICK));
                    assert_eq!(denied.deny_type, "Permission");
                }
                _ => {}
            }
        }
        if saw_server_config
            && saw_perm_update
            && saw_channel_remove
            && saw_user_remove
            && saw_perm_denied
        {
            break;
        }
    }

    assert!(saw_server_config);
    assert!(saw_perm_update);
    assert!(saw_channel_remove);
    assert!(saw_user_remove);
    assert!(saw_perm_denied);
    assert_eq!(tap.suggest_config_frames_seen(), 1);

    client.handle.disconnect();
    server_task.await.expect("server task");
}
