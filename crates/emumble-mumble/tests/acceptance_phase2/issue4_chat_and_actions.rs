//! Acceptance tests for Issue #4: Channel/tree/DM chat, XSS sanitization, RichTextBlock, and user actions.

use std::sync::Arc;
use std::time::Duration;

use emumble_core::events::{AppEvent, ChatTarget, RichTextBlockKind};
use emumble_mumble::{
    InMemoryTofuStore, MumbleClient, MumbleConnectRequest, NoopClientIdentityProvider,
    TofuTrustStore,
};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;
use prost::Message;

use super::harness::make_client;
use super::mock_server::MockMumbleServer;

#[tokio::test]
async fn chat_targets_xss_sanitization_rich_text_and_user_actions() {
    let server = Arc::new(MockMumbleServer::start(None).await);
    let endpoint = server.endpoint();
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &server.cert_details.to_summary())
        .unwrap();
    let (client, mut rx) = make_client(store, Arc::new(NoopClientIdentityProvider));

    let srv = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let mut conn = server.accept_tls().await.unwrap();
            conn.complete_login(&server, 1, 72_000, "chat").await;

            // Expect channel, tree, and DM TextMessages + user actions + stats + user list
            let mut targets_seen = [false; 3];
            let (mut got_join, mut got_mute, mut got_deaf, mut got_comment) =
                (false, false, false, false);
            let (mut got_reg, mut got_rename, mut got_stats, mut got_ul) =
                (false, false, false, false);

            while !(targets_seen.iter().all(|&b| b)
                && got_join
                && got_mute
                && got_deaf
                && got_comment
                && got_reg
                && got_rename
                && got_stats
                && got_ul)
            {
                let f = conn.recv_non_ping().await.unwrap();
                match MessageType::from_u16(f.kind) {
                    Some(MessageType::TextMessage) => {
                        let t = proto::TextMessage::decode(f.payload).unwrap();
                        if t.channel_id == vec![1] && t.message == "chan msg" {
                            targets_seen[0] = true;
                        } else if t.tree_id == vec![0] && t.message == "tree msg" {
                            targets_seen[1] = true;
                        } else if t.session == vec![20] && t.message == "dm msg" {
                            targets_seen[2] = true;
                        }
                    }
                    Some(MessageType::UserState) => {
                        let u = proto::UserState::decode(f.payload).unwrap();
                        if u.channel_id == Some(1) {
                            got_join = true;
                        } else if u.self_deaf == Some(true) {
                            got_deaf = true;
                        } else if u.self_mute == Some(true) {
                            got_mute = true;
                        } else if u.comment.as_deref() == Some("<i>Ready</i>") {
                            got_comment = true;
                        } else if u.user_id == Some(0) {
                            got_reg = true;
                        }
                    }
                    Some(MessageType::UserList) => {
                        let ul = proto::UserList::decode(f.payload).unwrap();
                        if ul.users.is_empty() {
                            got_ul = true;
                            conn.send_msg(
                                MessageType::UserList,
                                &proto::UserList {
                                    users: vec![proto::user_list::User {
                                        user_id: 9,
                                        name: Some("alice".to_owned()),
                                        last_seen: Some("2026-01-01T00:00:00Z".to_owned()),
                                        last_channel: Some(1),
                                    }],
                                },
                            )
                            .await;
                        } else {
                            assert_eq!(ul.users[0].user_id, 9);
                            assert_eq!(ul.users[0].name.as_deref(), Some("alice-renamed"));
                            got_rename = true;
                        }
                    }
                    Some(MessageType::UserStats) => {
                        let req = proto::UserStats::decode(f.payload).unwrap();
                        assert_eq!(req.session, Some(1));
                        got_stats = true;
                        conn.send_msg(
                            MessageType::UserStats,
                            &proto::UserStats {
                                session: Some(1),
                                strong_certificate: Some(true),
                                onlinesecs: Some(120),
                                idlesecs: Some(5),
                                ..Default::default()
                            },
                        )
                        .await;
                    }
                    other => panic!("unexpected frame {other:?}"),
                }
            }

            // 1) XSS TextMessage under allow_html = true
            conn.send_msg(
                MessageType::TextMessage,
                &proto::TextMessage {
                    actor: Some(20),
                    channel_id: vec![1],
                    message: "<p><b>Hello</b> <a href=\"https://example.com\" onclick=\"evil()\">site</a>\
                        <a href=\"javascript:alert(1)\">bad</a><script>alert(1)</script><img src=x onerror=alert(1)></p>"
                        .to_owned(),
                    ..Default::default()
                },
            )
            .await;

            // 2) Flip allow_html = false and send raw tags -> must be escaped safely
            conn.send_msg(
                MessageType::ServerConfig,
                &proto::ServerConfig {
                    allow_html: Some(false),
                    ..Default::default()
                },
            )
            .await;
            conn.send_msg(
                MessageType::TextMessage,
                &proto::TextMessage {
                    actor: Some(20),
                    session: vec![1],
                    message: "<script>alert(2)</script>".to_owned(),
                    ..Default::default()
                },
            )
            .await;

            let _ = conn.recv_frame().await;
        }
    });

    client
        .connect(MumbleConnectRequest::new(endpoint, "alice"))
        .await
        .unwrap();

    // Channel, tree, and DM TextMessages
    for (target, body) in [
        (
            ChatTarget {
                channels: vec![1],
                ..Default::default()
            },
            "chan msg",
        ),
        (
            ChatTarget {
                trees: vec![0],
                ..Default::default()
            },
            "tree msg",
        ),
        (
            ChatTarget {
                sessions: vec![20],
                ..Default::default()
            },
            "dm msg",
        ),
    ] {
        client.send_text_message(&target, body).unwrap();
    }

    // User actions
    client.join_channel(1).unwrap();
    client.set_self_mute(true).unwrap();
    client.set_self_deaf(true).unwrap();
    client.set_comment("<i>Ready</i>").unwrap();
    client.register_self().unwrap();
    client.query_user_list().unwrap();
    client
        .update_registered_user(9, Some("alice-renamed"))
        .unwrap();
    client.request_user_stats(1, false).unwrap();

    let (mut saw_html_msg, mut saw_plain_msg, mut saw_stats, mut saw_ul) =
        (false, false, false, false);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
    while !(saw_html_msg && saw_plain_msg && saw_stats && saw_ul) {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(rem, rx.recv()).await.unwrap().unwrap() {
            AppEvent::UserStatsReceived(st) => {
                assert!(st.strong_certificate);
                assert_eq!(st.onlinesecs, Some(120));
                saw_stats = true;
            }
            AppEvent::UserListReceived(ul) => {
                assert_eq!(ul.len(), 1);
                assert_eq!(ul[0].name, "alice");
                saw_ul = true;
            }
            AppEvent::TextMessageReceived(msg) if !msg.target.channels.is_empty() => {
                assert!(!msg.html.contains("script"));
                assert!(!msg.html.contains("onerror"));
                assert!(!msg.html.contains("javascript:"));
                assert!(msg.html.contains("<b>Hello</b>"));
                assert!(msg.html.contains("https://example.com"));
                assert_eq!(msg.spans[0].kind, RichTextBlockKind::Paragraph);
                assert!(
                    msg.spans[0]
                        .spans
                        .iter()
                        .any(|s| s.style.bold && s.text == "Hello")
                );
                assert!(
                    msg.spans[0]
                        .spans
                        .iter()
                        .any(|s| s.link_href.as_deref() == Some("https://example.com"))
                );
                saw_html_msg = true;
            }
            AppEvent::TextMessageReceived(msg) if !msg.target.sessions.is_empty() => {
                assert_eq!(msg.html, "&lt;script&gt;alert(2)&lt;/script&gt;");
                assert_eq!(msg.spans[0].spans[0].text, "<script>alert(2)</script>");
                saw_plain_msg = true;
            }
            _ => {}
        }
    }

    client.disconnect().await.unwrap();
    srv.await.unwrap();
}
