use std::time::Duration;

use emumble_vdo::VdoSignalingState;
use emumble_vdo::protocol::crypto::{encode_peer_payload, hash_stream_id_for_mode};
use emumble_vdo::protocol::sanitize::{DEFAULT_SALT, PasswordMode};
use emumble_vdo::protocol::wire::{
    InboundSignalMessage, OutboundSignalMessage, PeerPayload, PeerRoute,
};
use emumble_vdo::signal_server::SignalServer;
use emumble_vdo::signaling::{ReconnectPolicy, SignalingClient, SignalingEvent};
use emumble_vdo::{LiveVdoCoordinator, VdoCoordinator, VdoCoordinatorEvent, VdoVideoCodec};
use serde_json::json;

use crate::helpers::{local_config, pub_req, room, sub_req, wait_stream_active};

#[tokio::test]
async fn regression_signaling_backoff_not_skipped_by_send() {
    let server1 = SignalServer::bind("127.0.0.1:0").await.unwrap();
    let addr = server1.local_addr();
    let url = server1.url();
    let policy = ReconnectPolicy {
        initial_delay_ms: 400,
        max_delay_ms: 400,
        max_attempts: 5,
    };
    let (client, mut events) = SignalingClient::connect(url, Duration::from_secs(2), policy)
        .await
        .unwrap();
    server1.shutdown().await;

    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if matches!(
                events.recv().await,
                Ok(SignalingEvent::StateChanged(
                    VdoSignalingState::Reconnecting
                ))
            ) {
                break;
            }
        }
    })
    .await
    .unwrap();

    let t0 = tokio::time::Instant::now();
    let _server2 = SignalServer::bind(&addr.to_string()).await.unwrap();
    let _ = client.send(OutboundSignalMessage::Play {
        stream_id: "x".to_owned(),
    });
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if matches!(
                events.recv().await,
                Ok(SignalingEvent::StateChanged(VdoSignalingState::Connected))
            ) {
                break;
            }
        }
    })
    .await
    .unwrap();
    let elapsed = t0.elapsed();
    assert!(
        elapsed >= Duration::from_millis(300),
        "backoff sleep was cancelled by Send command! elapsed={elapsed:?}"
    );
    client.disconnect().await;
}

#[tokio::test]
async fn regression_resubscribe_password_change_clears_stale_hashed_lookup() {
    let server = SignalServer::bind("127.0.0.1:0").await.unwrap();
    let sub_coord = LiveVdoCoordinator::new();
    let mut sub_events = sub_coord.subscribe_events();
    sub_coord
        .join_room(local_config(server.url()), room("stale_room"))
        .await
        .unwrap();

    let wrong_pw = PasswordMode::Custom("old_pw".into());
    let right_pw = PasswordMode::Custom("new_pw".into());
    let old_hashed = hash_stream_id_for_mode("stale_cam", &wrong_pw, DEFAULT_SALT);

    let (spoof_pub, mut spoof_rx) = SignalingClient::connect(
        server.url(),
        Duration::from_secs(2),
        ReconnectPolicy::default(),
    )
    .await
    .unwrap();
    spoof_pub.seed_stream(old_hashed.clone()).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;

    sub_coord
        .subscribe_with_options(
            sub_req("stale_room", "stale_cam", Some("old_pw")),
            wrong_pw.clone(),
        )
        .await
        .unwrap();
    let sub_uuid = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Ok(SignalingEvent::Message(InboundSignalMessage::OfferSdp { route })) =
                spoof_rx.recv().await
            {
                return route.peer_uuid;
            }
        }
    })
    .await
    .unwrap();

    sub_coord
        .subscribe_with_options(
            sub_req("stale_room", "stale_cam", Some("new_pw")),
            right_pw.clone(),
        )
        .await
        .unwrap();

    let pub_coord = LiveVdoCoordinator::new();
    pub_coord
        .join_room(local_config(server.url()), room("stale_room"))
        .await
        .unwrap();
    pub_coord
        .start_publish_with_options(
            pub_req(
                "stale_room",
                "stale_cam",
                VdoVideoCodec::H264,
                false,
                Some("new_pw"),
            ),
            right_pw,
        )
        .await
        .unwrap();
    wait_stream_active(&mut sub_events, "stale_cam").await;

    let (ct, iv) = encode_peer_payload(
        &json!({"type": "offer", "sdp": "v=0\r\n"}),
        &wrong_pw,
        DEFAULT_SALT,
    )
    .unwrap();
    spoof_pub
        .send(OutboundSignalMessage::Description {
            route: PeerRoute {
                peer_uuid: sub_uuid,
                stream_id: Some(old_hashed),
                session: None,
            },
            payload: PeerPayload {
                data: ct,
                vector: iv,
                kind: Some("offer".into()),
            },
        })
        .unwrap();

    tokio::time::sleep(Duration::from_millis(150)).await;
    while let Ok(ev) = sub_events.try_recv() {
        assert!(
            !matches!(ev, VdoCoordinatorEvent::PasswordFailed { .. }),
            "stale old_hashed lookup poisoned new subscription: {ev:?}"
        );
    }

    spoof_pub.disconnect().await;
    sub_coord.disconnect().await.unwrap();
    pub_coord.disconnect().await.unwrap();
    server.shutdown().await;
}
