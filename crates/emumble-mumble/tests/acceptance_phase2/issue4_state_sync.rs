//! Acceptance tests for Issue #4: Server state sync, welcome preservation, tree, and permissions.

use std::sync::Arc;
use std::time::Duration;

use emumble_core::events::AppEvent;
use emumble_mumble::session::EventTranslator;
use emumble_mumble::{
    InMemoryTofuStore, MumbleClient, MumbleConnectRequest, NoopClientIdentityProvider,
    TofuTrustStore,
};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;
use mumble_client_protocol::version::MumbleVersion;
use prost::Message;

use super::harness::make_client;
use super::mock_server::MockMumbleServer;

#[tokio::test]
async fn state_sync_welcome_preservation_tree_and_permissions() {
    let server = Arc::new(MockMumbleServer::start(None).await);
    let endpoint = server.endpoint();
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &server.cert_details.to_summary())
        .unwrap();
    let (client, mut rx) = make_client(store, Arc::new(NoopClientIdentityProvider));

    let (post_connect_tx, post_connect_rx) = tokio::sync::oneshot::channel::<()>();
    let (remove_tx, remove_rx) = tokio::sync::oneshot::channel::<()>();

    let srv = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let mut conn = server.accept_tls().await.unwrap();
            conn.complete_login(&server, 1, 72_000, "<b>Sync Welcome</b>")
                .await;
            post_connect_rx.await.expect("post-connect barrier");

            // ServerConfig with a DIFFERENT welcome_text must NOT clobber ServerSync welcome!
            conn.send_msg(
                MessageType::ServerConfig,
                &proto::ServerConfig {
                    max_bandwidth: Some(64_000),
                    allow_html: Some(true),
                    message_length: Some(256),
                    image_message_length: Some(4096),
                    max_users: Some(50),
                    recording_allowed: Some(false),
                    welcome_text: Some("<i>Config Should Not Clobber</i>".to_owned()),
                },
            )
            .await;
            conn.send_msg(
                MessageType::SuggestConfig,
                &proto::SuggestConfig {
                    version_v1: None,
                    version_v2: Some(MumbleVersion::new(1, 5, 735).to_v2()),
                    positional: Some(true),
                    push_to_talk: Some(true),
                },
            )
            .await;
            conn.send_msg(
                MessageType::ChannelState,
                &proto::ChannelState {
                    channel_id: Some(2),
                    parent: Some(0),
                    name: Some("Lobby".to_owned()),
                    description: Some("<p>Main</p><script>x()</script>".to_owned()),
                    temporary: Some(false),
                    position: Some(5),
                    max_users: Some(12),
                    ..Default::default()
                },
            )
            .await;
            conn.send_msg(
                MessageType::UserState,
                &proto::UserState {
                    session: Some(20),
                    user_id: Some(42),
                    name: Some("bob".to_owned()),
                    channel_id: Some(2),
                    mute: Some(true),
                    priority_speaker: Some(true),
                    hash: Some("deadbeef".to_owned()),
                    ..Default::default()
                },
            )
            .await;

            let q = conn.recv_non_ping().await.unwrap();
            assert_eq!(q.kind, MessageType::PermissionQuery as u16);
            conn.send_msg(
                MessageType::PermissionQuery,
                &proto::PermissionQuery {
                    channel_id: Some(2),
                    permissions: Some(0x1f),
                    flush: Some(false),
                },
            )
            .await;
            conn.send_msg(
                MessageType::PermissionDenied,
                &proto::PermissionDenied {
                    permission: Some(0x08),
                    channel_id: Some(2),
                    session: Some(1),
                    reason: Some("no mute perm".to_owned()),
                    r#type: Some(proto::permission_denied::DenyType::Permission as i32),
                    name: None,
                },
            )
            .await;
            remove_rx.await.expect("remove barrier");
            conn.send_msg(
                MessageType::UserRemove,
                &proto::UserRemove {
                    session: 20,
                    actor: Some(1),
                    reason: Some("bye".to_owned()),
                    ban: Some(false),
                    ban_certificate: None,
                    ban_ip: None,
                },
            )
            .await;
            conn.send_msg(
                MessageType::ChannelRemove,
                &proto::ChannelRemove { channel_id: 2 },
            )
            .await;
            let _ = conn.recv_frame().await;
        }
    });

    client
        .connect(MumbleConnectRequest::new(endpoint, "alice"))
        .await
        .unwrap();
    let _ = post_connect_tx.send(());
    client.query_permissions(2).unwrap();

    // Phase A: wait for permissions & denial before the server removes channel 2 and user 20.
    let (mut got_perms, mut got_denied) = (false, false);
    let perms_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !(got_perms && got_denied) {
        let rem = perms_deadline.saturating_duration_since(tokio::time::Instant::now());
        let ev = tokio::time::timeout(rem, rx.recv())
            .await
            .expect("timed out waiting for PermissionsUpdated / PermissionDenied")
            .expect("event channel closed");
        match ev {
            AppEvent::PermissionsUpdated {
                channel_id: 2,
                permissions: 0x1f,
            } => got_perms = true,
            AppEvent::PermissionDenied(d) if d.reason.as_deref() == Some("no mute perm") => {
                got_denied = true;
            }
            _ => {}
        }
    }

    let mid = client.server_snapshot().expect("mid snapshot");
    assert!(mid.channels.iter().any(|c| c.id == 2));
    assert!(mid.users.iter().any(|u| u.session == 20));
    let _ = remove_tx.send(());

    // Phase B: wait for channel and user removals after releasing the barrier.
    let (mut got_ch_rm, mut got_u_rm) = (false, false);
    let rm_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !(got_ch_rm && got_u_rm) {
        let rem = rm_deadline.saturating_duration_since(tokio::time::Instant::now());
        let ev = tokio::time::timeout(rem, rx.recv())
            .await
            .expect("timed out waiting for ChannelRemoved / UserRemoved")
            .expect("event channel closed");
        match ev {
            AppEvent::ChannelRemoved { channel_id: 2 } => got_ch_rm = true,
            AppEvent::UserRemoved { session: 20, .. } => got_u_rm = true,
            _ => {}
        }
    }

    let snap = client.server_snapshot().expect("snapshot");
    assert_eq!(snap.own_session, 1);
    assert_eq!(
        snap.config.welcome_text_html.as_deref(),
        Some("<b>Sync Welcome</b>")
    );
    assert_eq!(snap.config.max_bandwidth, Some(64_000));
    assert_eq!(snap.config.message_length, Some(256));
    assert_eq!(snap.config.image_message_length, Some(4096));
    assert_eq!(snap.config.max_users, Some(50));
    assert!(!snap.config.recording_allowed);
    assert_eq!(client.suggest_config_frames_seen(), 1);
    assert!(!snap.channels.iter().any(|c| c.id == 2));
    assert!(!snap.users.iter().any(|u| u.session == 20));

    let mut tr = EventTranslator::new();
    let suggest_bytes = proto::SuggestConfig {
        version_v1: None,
        version_v2: Some(MumbleVersion::new(1, 5, 735).to_v2()),
        positional: Some(true),
        push_to_talk: Some(true),
    }
    .encode_to_vec();
    let suggest_evs = tr.translate_suggest_config_bytes(&suggest_bytes).unwrap();
    let AppEvent::ServerConfigUpdated(suggest_cfg) = &suggest_evs[0] else {
        panic!("expected ServerConfigUpdated");
    };
    assert_eq!(suggest_cfg.suggest_positional, Some(true));
    assert_eq!(suggest_cfg.suggest_push_to_talk, Some(true));

    client.disconnect().await.unwrap();
    srv.await.unwrap();
}
