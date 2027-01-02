use emumble_core::events::{AppEvent, ChatTarget, VoiceTargetChannelSpec};
use emumble_mumble::session::{
    EventTranslator, SessionError, join_channel, query_acl, query_permissions, query_user_list,
    request_user_stats, send_text, send_voice_target, set_access_tokens, set_comment,
    set_self_deaf, set_self_mute,
};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;

use crate::mock_server::{MockMumbleServer, connect_client, decode_msg};

#[tokio::test]
async fn user_actions_text_chat_stats_and_user_list() {
    let server = MockMumbleServer::start(None).await;
    let port = server.port;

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
                    channel_id: Some(2),
                    parent: Some(0),
                    name: Some("Raid".to_owned()),
                    ..Default::default()
                },
            ],
            vec![proto::UserState {
                session: Some(1),
                name: Some("alice".to_owned()),
                channel_id: Some(0),
                ..Default::default()
            }],
            proto::ServerSync {
                session: Some(1),
                max_bandwidth: Some(72_000),
                welcome_text: None,
                permissions: Some(0x3ff),
            },
            Some(proto::ServerConfig {
                allow_html: Some(true),
                message_length: Some(32),
                ..Default::default()
            }),
        )
        .await;

        let mut seen_join = false;
        let mut seen_mute = false;
        let mut seen_deaf = false;
        let mut seen_comment = false;
        let mut seen_text = false;
        let mut seen_perms = false;
        let mut seen_acl = false;
        let mut seen_tokens = false;
        let mut seen_vt = false;
        let mut seen_stats = false;
        let mut seen_ul = false;

        while !(seen_join
            && seen_mute
            && seen_deaf
            && seen_comment
            && seen_text
            && seen_perms
            && seen_acl
            && seen_tokens
            && seen_vt
            && seen_stats
            && seen_ul)
        {
            let frame = conn.recv_non_ping().await.expect("expected control frame");
            match MessageType::from_u16(frame.kind) {
                Some(MessageType::UserState) => {
                    let u = decode_msg::<proto::UserState>(&frame);
                    if u.channel_id == Some(2) {
                        seen_join = true;
                    } else if u.self_deaf == Some(true) {
                        assert_eq!(u.self_mute, Some(true));
                        seen_deaf = true;
                    } else if u.self_mute == Some(true) {
                        seen_mute = true;
                    } else if u.comment.as_deref() == Some("<b>AFK</b>") {
                        seen_comment = true;
                    }
                }
                Some(MessageType::TextMessage) => {
                    let t = decode_msg::<proto::TextMessage>(&frame);
                    assert_eq!(t.channel_id, vec![2]);
                    assert_eq!(t.tree_id, vec![0]);
                    assert_eq!(t.session, vec![9]);
                    assert_eq!(t.message, "hello team");
                    seen_text = true;
                }
                Some(MessageType::PermissionQuery) => {
                    assert_eq!(
                        decode_msg::<proto::PermissionQuery>(&frame).channel_id,
                        Some(2)
                    );
                    seen_perms = true;
                }
                Some(MessageType::Acl) => {
                    let acl = decode_msg::<proto::Acl>(&frame);
                    assert_eq!((acl.channel_id, acl.query), (2, Some(true)));
                    seen_acl = true;
                }
                Some(MessageType::Authenticate) => {
                    assert_eq!(
                        decode_msg::<proto::Authenticate>(&frame).tokens,
                        vec!["secret-tok"]
                    );
                    seen_tokens = true;
                }
                Some(MessageType::VoiceTarget) => {
                    let vt = decode_msg::<proto::VoiceTarget>(&frame);
                    assert_eq!(vt.id, Some(3));
                    assert_eq!(vt.targets.len(), 2);
                    seen_vt = true;
                }
                Some(MessageType::UserStats) => {
                    assert_eq!(decode_msg::<proto::UserStats>(&frame).session, Some(1));
                    seen_stats = true;
                    conn.send_msg(
                        MessageType::UserStats,
                        &proto::UserStats {
                            session: Some(1),
                            strong_certificate: Some(true),
                            onlinesecs: Some(45),
                            ..Default::default()
                        },
                    )
                    .await;
                }
                Some(MessageType::UserList) => {
                    seen_ul = true;
                    conn.send_msg(
                        MessageType::UserList,
                        &proto::UserList {
                            users: vec![proto::user_list::User {
                                user_id: 4,
                                name: Some("alice".to_owned()),
                                last_seen: None,
                                last_channel: Some(2),
                            }],
                        },
                    )
                    .await;
                }
                other => panic!("unexpected frame {other:?}"),
            }
        }

        conn.send_msg(
            MessageType::TextMessage,
            &proto::TextMessage {
                actor: Some(9),
                session: vec![1],
                channel_id: vec![],
                tree_id: vec![],
                message: "<p>Hi <a href=\"https://example.org\">link</a><script>x</script></p>"
                    .to_owned(),
            },
        )
        .await;

        let _ = conn.recv_frame().await;
    });

    let mut client = connect_client(port, "alice", None).await;
    let mut translator = EventTranslator::from_handle(&client.handle);

    // Keep paced messages <= 4 before an unpaced step or test only 4 paced messages in a burst
    // (join, mute, deaf, comment) + unpaced queries, then wait for flush or send text in burst.
    join_channel(&client.handle, 2).expect("join");
    set_self_mute(&client.handle, true).expect("mute");
    set_self_deaf(&client.handle, true).expect("deaf");
    set_comment(&client.handle, "<b>AFK</b>").expect("comment");

    let too_long = send_text(
        &client.handle,
        &ChatTarget {
            channels: vec![2],
            ..Default::default()
        },
        &"x".repeat(33),
    );
    assert!(matches!(
        too_long,
        Err(SessionError::MessageTooLong {
            limit: 32,
            actual: 33
        })
    ));

    send_text(
        &client.handle,
        &ChatTarget {
            sessions: vec![9],
            channels: vec![2],
            trees: vec![0],
        },
        "hello team",
    )
    .expect("send text");

    query_permissions(&client.handle, 2).expect("query perms");
    query_acl(&client.handle, 2).expect("query acl");
    set_access_tokens(&client.handle, vec!["secret-tok".to_owned()]).expect("tokens");

    assert!(send_voice_target(&client.handle, 0, &[9], &[]).is_err());
    assert!(send_voice_target(&client.handle, 31, &[9], &[]).is_err());
    send_voice_target(
        &client.handle,
        3,
        &[9],
        &[VoiceTargetChannelSpec {
            channel_id: 2,
            children: true,
            links: false,
            group: Some("squad".to_owned()),
        }],
    )
    .expect("voice target");

    request_user_stats(&client.handle, 1, false).expect("stats");
    query_user_list(&client.handle).expect("user list");

    let mut got_stats = false;
    let mut got_users = false;
    let mut got_text = false;
    while let Some(ev) = client.events.recv().await {
        for app_ev in translator.translate_event(ev, Some(&client.handle)) {
            match app_ev {
                AppEvent::UserStatsReceived(stats) => {
                    got_stats = true;
                    assert!(stats.strong_certificate);
                    assert_eq!(stats.onlinesecs, Some(45));
                }
                AppEvent::UserListReceived(list) => {
                    got_users = true;
                    assert_eq!(list[0].user_id, 4);
                }
                AppEvent::TextMessageReceived(msg) => {
                    got_text = true;
                    assert!(!msg.html.contains("script"));
                    assert_eq!(
                        msg.spans[0].spans[1].link_href.as_deref(),
                        Some("https://example.org")
                    );
                }
                _ => {}
            }
        }
        if got_stats && got_users && got_text {
            break;
        }
    }

    assert!(got_stats && got_users && got_text);
    client.handle.disconnect();
    server_task.await.expect("server task");
}
