use emumble_core::events::ChatTarget;
use emumble_mumble::session::{SessionError, send_text};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;

use crate::mock_server::{MockMumbleServer, connect_client, decode_msg};

#[tokio::test]
async fn image_messages_use_image_length_limit_while_text_uses_message_limit() {
    let server = MockMumbleServer::start(None).await;
    let port = server.port;
    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];
    let image_html = emumble_mumble::image_message_html("image/png", &png).expect("image html");
    let expected = image_html.clone();

    let server_task = tokio::spawn(async move {
        let mut conn = server.accept_tls().await.expect("accept tls");
        conn.complete_login_custom(
            vec![proto::ChannelState {
                channel_id: Some(0),
                name: Some("Root".to_owned()),
                ..Default::default()
            }],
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
                image_message_length: Some(512),
                ..Default::default()
            }),
        )
        .await;
        let frame = conn.recv_non_ping().await.expect("expected control frame");
        assert_eq!(
            MessageType::from_u16(frame.kind),
            Some(MessageType::TextMessage)
        );
        let msg = decode_msg::<proto::TextMessage>(&frame);
        assert_eq!(msg.channel_id, vec![0]);
        assert_eq!(msg.message, expected);
        let _ = conn.recv_frame().await;
    });

    let client = connect_client(port, "alice", None).await;
    let target = ChatTarget {
        channels: vec![0],
        ..ChatTarget::default()
    };
    assert!(image_html.chars().count() > 32);
    assert!(matches!(
        send_text(&client.handle, &target, &"x".repeat(33)),
        Err(SessionError::MessageTooLong { limit: 32, .. })
    ));
    send_text(&client.handle, &target, &image_html).expect("image under image limit");
    client.handle.disconnect();
    server_task.await.expect("server task");
}
