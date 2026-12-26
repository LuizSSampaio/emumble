use std::time::Duration;

use emumble_vdo::VdoSignalingState;
use emumble_vdo::protocol::crypto::{
    decode_peer_payload, encode_peer_payload, hash_room_for_mode, hash_stream_id_for_mode,
};
use emumble_vdo::protocol::sanitize::{DEFAULT_SALT, PasswordMode};
use emumble_vdo::protocol::wire::InboundSignalMessage;
use emumble_vdo::signal_server::SignalServer;
use emumble_vdo::signaling::{ReconnectPolicy, SignalingClient, SignalingEvent};
use serde_json::json;

#[test]
fn password_modes_literal_false_zero_off_and_disabled_wire_contracts() {
    assert_eq!(
        hash_stream_id_for_mode("cam", &PasswordMode::Default, DEFAULT_SALT),
        "cam808d64"
    );
    assert_eq!(
        hash_stream_id_for_mode("cam", &PasswordMode::Disabled, DEFAULT_SALT),
        "cam"
    );
    assert_eq!(
        hash_room_for_mode("myroom", &PasswordMode::Disabled, DEFAULT_SALT),
        "myroom"
    );

    // Literal "false", "0", "off" are encrypted Custom passwords, NOT Disabled.
    for literal in ["false", "0", "off"] {
        let mode = PasswordMode::from_parts(Some(literal), false).unwrap();
        assert_eq!(mode, PasswordMode::Custom(literal.to_owned()));
        assert!(mode.is_encrypted());
        assert_ne!(hash_stream_id_for_mode("cam", &mode, DEFAULT_SALT), "cam");
        let payload = json!({"type": "offer", "sdp": "v=0"});
        let (wire, iv) = encode_peer_payload(&payload, &mode, DEFAULT_SALT).unwrap();
        assert!(iv.is_some());
        assert!(wire.is_string());
        assert_eq!(
            decode_peer_payload(&wire, iv.as_deref(), &mode, DEFAULT_SALT).unwrap(),
            payload
        );
    }

    let unicode_mode = PasswordMode::from_parts(Some("p w%&é"), false).unwrap();
    assert_eq!(
        hash_stream_id_for_mode("mystream", &unicode_mode, DEFAULT_SALT),
        "mystream6b7450"
    );

    let disabled = PasswordMode::from_parts(None, true).unwrap();
    let plain = json!({"type": "answer", "sdp": "v=0"});
    let (wire_plain, iv_plain) = encode_peer_payload(&plain, &disabled, DEFAULT_SALT).unwrap();
    assert!(iv_plain.is_none());
    assert_eq!(wire_plain, plain);
    assert_eq!(
        decode_peer_payload(&wire_plain, None, &disabled, DEFAULT_SALT).unwrap(),
        plain
    );
}

#[tokio::test]
async fn signaling_client_reconnect_replays_active_intents_and_stops_cleanly() {
    let server1 = SignalServer::bind("127.0.0.1:0").await.unwrap();
    let addr = server1.local_addr();
    let url = server1.url();

    let policy = ReconnectPolicy {
        initial_delay_ms: 50,
        max_delay_ms: 150,
        max_attempts: 10,
    };
    let (client, mut events) =
        SignalingClient::connect(url.clone(), Duration::from_secs(2), policy)
            .await
            .unwrap();

    let room = hash_room_for_mode("reconnect_room", &PasswordMode::Default, DEFAULT_SALT);
    let stream = hash_stream_id_for_mode("reconn_cam", &PasswordMode::Default, DEFAULT_SALT);
    client.join_room(room.clone(), false, None).unwrap();
    client.seed_stream(stream.clone()).unwrap();

    // Drop the first server and rebind on the same address to force a reconnect.
    server1.shutdown().await;
    let server2 = SignalServer::bind(&addr.to_string()).await.unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        let mut saw_reconnecting = false;
        loop {
            match events.recv().await {
                Ok(SignalingEvent::StateChanged(VdoSignalingState::Reconnecting)) => {
                    saw_reconnecting = true;
                }
                Ok(SignalingEvent::StateChanged(VdoSignalingState::Connected))
                    if saw_reconnecting =>
                {
                    return;
                }
                _ => {}
            }
        }
    })
    .await
    .expect("client should transition Reconnecting -> Connected");

    // Verify a fresh viewer sees the replayed room + seeded stream on server2.
    let (viewer, mut viewer_rx) =
        SignalingClient::connect(url, Duration::from_secs(2), ReconnectPolicy::default())
            .await
            .unwrap();
    viewer.join_room(room, false, None).unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match viewer_rx.recv().await {
                Ok(SignalingEvent::Message(InboundSignalMessage::Listing { streams, .. }))
                    if streams.iter().any(|s| s == &stream) =>
                {
                    return;
                }
                Ok(SignalingEvent::Message(InboundSignalMessage::VideoAddedToRoom {
                    stream_id,
                    ..
                })) if stream_id == stream => {
                    return;
                }
                _ => {}
            }
        }
    })
    .await
    .expect("viewer should observe replayed seeded stream after reconnect");

    client.stop_seed(&stream);
    client.disconnect().await;
    assert_eq!(client.state(), VdoSignalingState::Disconnected);
    viewer.disconnect().await;
    server2.shutdown().await;
}
