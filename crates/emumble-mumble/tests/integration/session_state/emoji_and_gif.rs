use emumble_core::events::{AppEvent, ChatTarget};
use emumble_mumble::session::{EventTranslator, send_text};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;

use crate::mock_server::{MockMumbleServer, connect_client, decode_msg};

const ANIMATED_GIF: &[u8] = &[
    71, 73, 70, 56, 57, 97, 2, 0, 2, 0, 129, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 33,
    255, 11, 78, 69, 84, 83, 67, 65, 80, 69, 50, 46, 48, 3, 1, 0, 0, 0, 33, 249, 4, 0, 10, 0, 0, 0,
    44, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 132, 81, 0, 33, 249, 4, 0, 10, 0, 0, 0, 44, 0, 0, 0, 0, 2,
    0, 2, 0, 0, 2, 2, 140, 83, 0, 59,
];

fn login_sync(
    message_length: u32,
    image_message_length: u32,
) -> (
    Vec<proto::ChannelState>,
    Vec<proto::UserState>,
    proto::ServerSync,
    proto::ServerConfig,
) {
    (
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
        proto::ServerConfig {
            allow_html: Some(true),
            message_length: Some(message_length),
            image_message_length: Some(image_message_length),
            ..Default::default()
        },
    )
}

#[tokio::test]
async fn emoji_text_messages_roundtrip_over_standard_mumble_protocol() {
    let server = MockMumbleServer::start(None).await;
    let port = server.port;
    let outgoing = "Hi 👋🏽 🎉!";
    let incoming = "<p>Hello 😀 ❤️</p>";

    let server_task = tokio::spawn(async move {
        let mut conn = server.accept_tls().await.expect("accept tls");
        let (channels, users, sync, config) = login_sync(64, 8192);
        conn.complete_login_custom(channels, users, sync, Some(config))
            .await;

        let frame = conn.recv_non_ping().await.expect("expected control frame");
        assert_eq!(
            MessageType::from_u16(frame.kind),
            Some(MessageType::TextMessage)
        );
        let msg = decode_msg::<proto::TextMessage>(&frame);
        assert_eq!(msg.channel_id, vec![0]);
        assert_eq!(msg.message, outgoing);

        conn.send_msg(
            MessageType::TextMessage,
            &proto::TextMessage {
                actor: Some(9),
                session: vec![],
                channel_id: vec![0],
                tree_id: vec![],
                message: incoming.to_owned(),
            },
        )
        .await;
        let _ = conn.recv_frame().await;
    });

    let mut client = connect_client(port, "alice", None).await;
    let mut translator = EventTranslator::from_handle(&client.handle);
    let target = ChatTarget {
        channels: vec![0],
        ..ChatTarget::default()
    };
    send_text(&client.handle, &target, outgoing).expect("emoji text uses normal TextMessage");

    let mut received = None;
    while let Some(ev) = client.events.recv().await {
        for app_ev in translator.translate_event(ev, Some(&client.handle)) {
            if let AppEvent::TextMessageReceived(msg) = app_ev {
                received = Some(msg);
                break;
            }
        }
        if received.is_some() {
            break;
        }
    }
    let received = received.expect("incoming emoji message");
    assert_eq!(received.spans[0].spans[0].text, "Hello 😀 ❤️");
    client.handle.disconnect();
    server_task.await.expect("server task");
}

#[tokio::test]
async fn gif_messages_use_standard_mumble_inline_image_payload() {
    let server = MockMumbleServer::start(None).await;
    let port = server.port;
    let gif_html =
        emumble_mumble::image_message_html("image/gif", ANIMATED_GIF).expect("gif message html");
    assert!(gif_html.starts_with("<img src=\"data:image/gif;base64,"));
    let expected = gif_html.clone();
    let gif_uri = emumble_mumble::encode_image_data_uri("image/gif", ANIMATED_GIF)
        .expect("canonical gif data uri");
    let server_gif_uri = gif_uri.clone();

    let server_task = tokio::spawn(async move {
        let mut conn = server.accept_tls().await.expect("accept tls");
        let (channels, users, sync, config) = login_sync(32, 8192);
        conn.complete_login_custom(channels, users, sync, Some(config))
            .await;

        let frame = conn.recv_non_ping().await.expect("expected control frame");
        assert_eq!(
            MessageType::from_u16(frame.kind),
            Some(MessageType::TextMessage)
        );
        let msg = decode_msg::<proto::TextMessage>(&frame);
        assert_eq!(msg.channel_id, vec![0]);
        assert_eq!(msg.message, expected);
        assert_eq!(
            emumble_mumble::extract_image_sources(&msg.message),
            vec![server_gif_uri.clone()]
        );
        let source = emumble_mumble::extract_image_sources(&msg.message)
            .into_iter()
            .next()
            .expect("inline gif source");
        let (mime, bytes) = emumble_mumble::decode_image_data_uri(&source).expect("decode gif");
        assert_eq!(mime, "image/gif");
        assert_eq!(bytes, ANIMATED_GIF);

        conn.send_msg(
            MessageType::TextMessage,
            &proto::TextMessage {
                actor: Some(9),
                session: vec![],
                channel_id: vec![0],
                tree_id: vec![],
                message: format!("<p>incoming</p><img src=\"{server_gif_uri}\"/>"),
            },
        )
        .await;
        let _ = conn.recv_frame().await;
    });

    let mut client = connect_client(port, "alice", None).await;
    let mut translator = EventTranslator::from_handle(&client.handle);
    let target = ChatTarget {
        channels: vec![0],
        ..ChatTarget::default()
    };
    send_text(&client.handle, &target, &gif_html).expect("gif image under image limit");

    let mut received = None;
    while let Some(ev) = client.events.recv().await {
        for app_ev in translator.translate_event(ev, Some(&client.handle)) {
            if let AppEvent::TextMessageReceived(msg) = app_ev {
                received = Some(msg);
                break;
            }
        }
        if received.is_some() {
            break;
        }
    }
    let received = received.expect("incoming gif message");
    assert_eq!(received.spans[0].spans[0].text, "incoming");
    assert_eq!(
        emumble_mumble::extract_image_sources(&received.html),
        vec![gif_uri]
    );
    client.handle.disconnect();
    server_task.await.expect("server task");
}
