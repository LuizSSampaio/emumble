use std::time::Duration;

use emumble_vdo::protocol::crypto::hash_stream_id_for_mode;
use emumble_vdo::protocol::sanitize::{DEFAULT_SALT, PasswordMode};
use emumble_vdo::protocol::wire::{InboundSignalMessage, OutboundSignalMessage};
use emumble_vdo::signal_server::SignalServer;
use emumble_vdo::signaling::{ReconnectPolicy, SignalingClient, SignalingEvent};
use emumble_vdo::{LiveVdoCoordinator, VdoCoordinator, VdoVideoCodec};

use crate::helpers::{
    AudioSink, VideoSink, local_config, pub_req, push_burst, room, sub_req, wait_active,
    wait_audio, wait_video,
};

#[tokio::test]
async fn strict_vdo_wire_contract_description_ice_directions_and_session_echo() {
    let server = SignalServer::bind_strict("127.0.0.1:0").await.unwrap();
    let cfg = local_config(server.url());
    let pub_coord = LiveVdoCoordinator::new();
    let sub_coord = LiveVdoCoordinator::new();
    let v_sink = VideoSink::new();
    let a_sink = AudioSink::new();
    sub_coord.set_video_sink(Some(v_sink.clone()));
    sub_coord.set_audio_sink(Some(a_sink.clone()));
    let mut sub_ev = sub_coord.subscribe_events();

    pub_coord
        .start_publish_with_config(
            cfg.clone(),
            pub_req("strict_room", "cam_strict", VdoVideoCodec::H264, true, None),
            PasswordMode::Disabled,
        )
        .await
        .unwrap();
    sub_coord
        .subscribe_with_config(
            cfg,
            sub_req("strict_room", "cam_strict", None),
            Some(room("strict_room")),
            PasswordMode::Disabled,
        )
        .await
        .unwrap();

    wait_active(&mut sub_ev, "cam_strict").await;
    push_burst(&pub_coord, VdoVideoCodec::H264, 8, true).await;
    wait_video(&v_sink, "cam_strict", 3).await;
    wait_audio(&a_sink, "cam_strict", 3).await;

    let observed = server.observed_messages();
    let descriptions: Vec<_> = observed
        .iter()
        .filter(|m| m.get("description").is_some())
        .collect();
    assert!(
        descriptions.len() >= 2,
        "expected offer and answer descriptions"
    );
    let mut sessions = std::collections::BTreeSet::new();
    for desc in descriptions {
        assert!(
            desc.get("type").is_none(),
            "SDP description must NOT carry top-level type: {desc}"
        );
        let sess = desc
            .get("session")
            .and_then(|v| v.as_str())
            .expect("SDP description must include session ID");
        assert!(
            sess.len() == 8
                && sess
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()),
            "session ID must be 8-char [0-9a-z], got {sess:?}"
        );
        sessions.insert(sess.to_owned());
    }
    assert_eq!(sessions.len(), 1, "viewer must echo publisher session ID");

    let ice_types: std::collections::BTreeSet<_> = observed
        .iter()
        .filter(|m| m.get("candidate").is_some() || m.get("candidates").is_some())
        .filter_map(|m| m.get("type").and_then(|v| v.as_str()))
        .collect();
    assert!(
        ice_types.contains("local"),
        "expected publisher ICE type='local', got {ice_types:?}"
    );
    assert!(
        ice_types.contains("remote"),
        "expected viewer ICE type='remote', got {ice_types:?}"
    );

    sub_coord.disconnect().await.unwrap();
    pub_coord.disconnect().await.unwrap();
    server.shutdown().await;
}

#[tokio::test]
async fn strict_viewer_before_publisher_retries_on_videoaddedtoroom() {
    let server = SignalServer::bind_strict("127.0.0.1:0").await.unwrap();
    let cfg = local_config(server.url());
    let pub_coord = LiveVdoCoordinator::new();
    let sub_coord = LiveVdoCoordinator::new();
    let v_sink = VideoSink::new();
    sub_coord.set_video_sink(Some(v_sink.clone()));
    let mut sub_ev = sub_coord.subscribe_events();

    sub_coord
        .subscribe_with_config(
            cfg.clone(),
            sub_req("early_room", "late_cam", None),
            Some(room("early_room")),
            PasswordMode::Default,
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;

    pub_coord
        .start_publish_with_config(
            cfg,
            pub_req("early_room", "late_cam", VdoVideoCodec::Vp8, false, None),
            PasswordMode::Default,
        )
        .await
        .unwrap();

    wait_active(&mut sub_ev, "late_cam").await;
    push_burst(&pub_coord, VdoVideoCodec::Vp8, 8, false).await;
    wait_video(&v_sink, "late_cam", 3).await;

    sub_coord.disconnect().await.unwrap();
    pub_coord.disconnect().await.unwrap();
    server.shutdown().await;
}

#[tokio::test]
async fn strict_all_password_modes_standalone_link_and_reshare() {
    let server = SignalServer::bind_strict("127.0.0.1:0").await.unwrap();
    let cfg = local_config(server.url());
    let pub_coord = LiveVdoCoordinator::new();
    let sub_coord = LiveVdoCoordinator::new();
    let v_sink = VideoSink::new();
    sub_coord.set_video_sink(Some(v_sink.clone()));
    let mut sub_ev = sub_coord.subscribe_events();

    for (idx, (mode, pw)) in [
        (PasswordMode::Disabled, None),
        (PasswordMode::Default, None),
        (PasswordMode::Custom("hunter2!".into()), Some("hunter2!")),
    ]
    .into_iter()
    .enumerate()
    {
        let sid = format!("mode_cam_{idx}");
        pub_coord
            .start_publish_with_config(
                cfg.clone(),
                pub_req("pw_modes", &sid, VdoVideoCodec::H264, false, pw),
                mode.clone(),
            )
            .await
            .unwrap();
        sub_coord
            .subscribe_with_config(
                cfg.clone(),
                sub_req("pw_modes", &sid, pw),
                Some(room("pw_modes")),
                mode,
            )
            .await
            .unwrap();
        wait_active(&mut sub_ev, &sid).await;
        push_burst(&pub_coord, VdoVideoCodec::H264, 6, false).await;
        wait_video(&v_sink, &sid, 2).await;
        sub_coord.unsubscribe(sid.clone()).await.unwrap();
        pub_coord.stop_publish(sid).await.unwrap();
    }

    // Standalone roomless publisher + subscriber with join_room: None
    let (raw_pub, mut raw_pub_rx) = SignalingClient::connect(
        server.url(),
        Duration::from_secs(2),
        ReconnectPolicy::default(),
    )
    .await
    .unwrap();
    let _ = raw_pub.send(OutboundSignalMessage::Seed {
        stream_id: hash_stream_id_for_mode("solo_stream", &PasswordMode::Disabled, DEFAULT_SALT),
    });
    tokio::time::sleep(Duration::from_millis(40)).await;
    sub_coord
        .subscribe_with_config(
            cfg,
            sub_req("ignored_room", "solo_stream", None),
            None,
            PasswordMode::Disabled,
        )
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match raw_pub_rx.recv().await {
                Ok(SignalingEvent::Message(InboundSignalMessage::OfferSdp { route })) => {
                    assert!(
                        route.stream_id.is_none(),
                        "strict offerSDP must omit streamID: {route:?}"
                    );
                    return;
                }
                Ok(_) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(err) => panic!("raw_pub_rx closed before OfferSdp: {err}"),
            }
        }
    })
    .await
    .expect("standalone publisher should receive OfferSdp from roomless subscriber");
    raw_pub.disconnect().await;

    sub_coord.disconnect().await.unwrap();
    pub_coord.disconnect().await.unwrap();
    server.shutdown().await;
}
