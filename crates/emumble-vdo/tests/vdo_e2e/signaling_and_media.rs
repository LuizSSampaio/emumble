use std::time::Duration;

use emumble_vdo::protocol::crypto::{encode_peer_payload, hash_stream_id_for_mode};
use emumble_vdo::protocol::sanitize::{DEFAULT_SALT, PasswordMode};
use emumble_vdo::protocol::wire::{
    InboundSignalMessage, OutboundSignalMessage, PeerPayload, PeerRoute,
};
use emumble_vdo::signal_server::SignalServer;
use emumble_vdo::signaling::{ReconnectPolicy, SignalingClient, SignalingEvent};
use emumble_vdo::{LiveVdoCoordinator, VdoCoordinator, VdoCoordinatorEvent, VdoVideoCodec};
use serde_json::json;

use crate::helpers::{
    RecordingAudioSink, RecordingVideoSink, local_config, pub_req, push_sample_burst, room,
    sub_req, wait_audio_packets, wait_metrics, wait_stream_active, wait_video_frames,
};

#[tokio::test]
async fn publisher_subscriber_media_metrics_and_clean_restart() {
    let server = SignalServer::bind("127.0.0.1:0").await.unwrap();
    let pub_coord = LiveVdoCoordinator::new();
    let sub_coord = LiveVdoCoordinator::new();

    let video_sink = RecordingVideoSink::new();
    let audio_sink = RecordingAudioSink::new();
    sub_coord.set_video_sink(Some(video_sink.clone()));
    sub_coord.set_audio_sink(Some(audio_sink.clone()));

    let mut pub_events = pub_coord.subscribe_events();
    let mut sub_events = sub_coord.subscribe_events();

    pub_coord
        .join_room(local_config(server.url()), room("room_e2e"))
        .await
        .unwrap();
    sub_coord
        .join_room(local_config(server.url()), room("room_e2e"))
        .await
        .unwrap();

    pub_coord
        .start_publish_with_options(
            pub_req("room_e2e", "screen1", VdoVideoCodec::H264, true, None),
            PasswordMode::Default,
        )
        .await
        .unwrap();
    sub_coord
        .subscribe_with_options(sub_req("room_e2e", "screen1", None), PasswordMode::Default)
        .await
        .unwrap();

    wait_stream_active(&mut pub_events, "screen1").await;
    wait_stream_active(&mut sub_events, "screen1").await;

    push_sample_burst(&pub_coord, VdoVideoCodec::H264, 10, true).await;
    wait_video_frames(&video_sink, "screen1", 4).await;
    wait_audio_packets(&audio_sink, "screen1", 4).await;

    let frames = video_sink.frames.lock().unwrap().clone();
    assert!(frames.iter().any(|f| f.is_keyframe));
    assert!(frames.iter().all(|f| f.codec == VdoVideoCodec::H264));

    let (_, pub_ice) = wait_metrics(&mut pub_events, "screen1").await;
    let (_, sub_ice) = wait_metrics(&mut sub_events, "screen1").await;
    assert!(
        pub_ice == "connected" || pub_ice == "completed",
        "ice={pub_ice}"
    );
    assert!(
        sub_ice == "connected" || sub_ice == "completed",
        "ice={sub_ice}"
    );
    let cached = pub_coord
        .metrics("screen1")
        .expect("cached publisher metrics");
    assert_eq!(cached.width, 1280);
    assert_eq!(cached.height, 720);

    pub_coord.stop_publish("screen1".to_owned()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(VdoCoordinatorEvent::PeerClosed { stream_id, .. }) = sub_events.recv().await
                && stream_id == "screen1"
            {
                return;
            }
        }
    })
    .await
    .expect("subscriber should observe PeerClosed on stop_publish");

    // Restart stream without stale callbacks interfering
    pub_coord
        .start_publish_with_options(
            pub_req("room_e2e", "screen1", VdoVideoCodec::Vp8, false, None),
            PasswordMode::Disabled,
        )
        .await
        .unwrap();
    sub_coord
        .subscribe_with_options(sub_req("room_e2e", "screen1", None), PasswordMode::Disabled)
        .await
        .unwrap();
    wait_stream_active(&mut sub_events, "screen1").await;

    let before = video_sink.count_for("screen1");
    push_sample_burst(&pub_coord, VdoVideoCodec::Vp8, 8, false).await;
    wait_video_frames(&video_sink, "screen1", before + 3).await;

    sub_coord.disconnect().await.unwrap();
    pub_coord.disconnect().await.unwrap();
    server.shutdown().await;
}

#[tokio::test]
async fn password_mismatch_emits_password_failed_and_matching_succeeds() {
    let server = SignalServer::bind("127.0.0.1:0").await.unwrap();

    // Part 1: AES-CBC mismatch on inbound peer payload emits PasswordFailed
    let wrong_mode = PasswordMode::Custom("wrong_secret".into());
    let right_mode = PasswordMode::Custom("correct_secret".into());
    let hashed_for_sub = hash_stream_id_for_mode("pw_cam", &wrong_mode, DEFAULT_SALT);

    let (fake_pub, mut fake_rx) = SignalingClient::connect(
        server.url(),
        Duration::from_secs(2),
        ReconnectPolicy::default(),
    )
    .await
    .unwrap();
    fake_pub.seed_stream(hashed_for_sub.clone()).unwrap();

    let sub_coord = LiveVdoCoordinator::new();
    let mut sub_events = sub_coord.subscribe_events();
    sub_coord
        .join_room(local_config(server.url()), room("pw_room"))
        .await
        .unwrap();
    sub_coord
        .subscribe_with_options(
            sub_req("pw_room", "pw_cam", Some("wrong_secret")),
            wrong_mode,
        )
        .await
        .unwrap();

    let viewer_uuid = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(SignalingEvent::Message(InboundSignalMessage::OfferSdp { route })) =
                fake_rx.recv().await
            {
                return route.peer_uuid;
            }
        }
    })
    .await
    .expect("fake publisher should receive OfferSdp");

    let sdp = json!({"type": "offer", "sdp": "v=0\r\n"});
    let (ct, iv) = encode_peer_payload(&sdp, &right_mode, DEFAULT_SALT).unwrap();
    let route = PeerRoute {
        peer_uuid: viewer_uuid,
        stream_id: Some(hashed_for_sub),
        session: None,
    };
    fake_pub
        .send(OutboundSignalMessage::Description {
            route,
            payload: PeerPayload {
                data: ct,
                vector: iv,
                kind: Some("offer".into()),
            },
        })
        .unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(VdoCoordinatorEvent::PasswordFailed { stream_id }) = sub_events.recv().await
                && stream_id == "pw_cam"
            {
                return;
            }
        }
    })
    .await
    .expect("mismatched AES-CBC password must emit PasswordFailed");

    fake_pub.disconnect().await;
    sub_coord.disconnect().await.unwrap();

    // Part 2: Matching Custom password delivers media cleanly
    let pub_coord = LiveVdoCoordinator::new();
    let sub_ok = LiveVdoCoordinator::new();
    let video_sink = RecordingVideoSink::new();
    sub_ok.set_video_sink(Some(video_sink.clone()));
    let mut sub_ok_events = sub_ok.subscribe_events();

    pub_coord
        .join_room(local_config(server.url()), room("pw_room"))
        .await
        .unwrap();
    sub_ok
        .join_room(local_config(server.url()), room("pw_room"))
        .await
        .unwrap();

    pub_coord
        .start_publish_with_options(
            pub_req(
                "pw_room",
                "pw_cam",
                VdoVideoCodec::H264,
                false,
                Some("correct_secret"),
            ),
            right_mode.clone(),
        )
        .await
        .unwrap();
    sub_ok
        .subscribe_with_options(
            sub_req("pw_room", "pw_cam", Some("correct_secret")),
            right_mode,
        )
        .await
        .unwrap();

    wait_stream_active(&mut sub_ok_events, "pw_cam").await;
    push_sample_burst(&pub_coord, VdoVideoCodec::H264, 8, false).await;
    wait_video_frames(&video_sink, "pw_cam", 3).await;

    sub_ok.disconnect().await.unwrap();
    pub_coord.disconnect().await.unwrap();
    server.shutdown().await;
}
