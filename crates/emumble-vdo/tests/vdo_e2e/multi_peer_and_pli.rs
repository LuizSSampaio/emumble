use std::time::Duration;

use emumble_vdo::protocol::sanitize::PasswordMode;
use emumble_vdo::signal_server::SignalServer;
use emumble_vdo::{
    LiveVdoCoordinator, VdoCoordinator, VdoPublishRequest, VdoSubscribeRequest, VdoVideoCodec,
};

use crate::helpers::{
    RecordingAudioSink, RecordingKeyframeSink, RecordingVideoSink, local_config, push_sample_burst,
    room, wait_audio_packets, wait_stream_active, wait_video_frames,
};

#[tokio::test]
async fn publisher_fanout_to_two_subscribers_and_rtcp_pli_feedback() {
    let server = SignalServer::bind("127.0.0.1:0").await.unwrap();
    let pub_coord = LiveVdoCoordinator::new();
    let sub1 = LiveVdoCoordinator::new();
    let sub2 = LiveVdoCoordinator::new();

    let kf_sink = RecordingKeyframeSink::new();
    pub_coord.set_keyframe_sink(Some(kf_sink.clone()));

    let v1 = RecordingVideoSink::new();
    let a1 = RecordingAudioSink::new();
    sub1.set_video_sink(Some(v1.clone()));
    sub1.set_audio_sink(Some(a1.clone()));

    let v2 = RecordingVideoSink::new();
    let a2 = RecordingAudioSink::new();
    sub2.set_video_sink(Some(v2.clone()));
    sub2.set_audio_sink(Some(a2.clone()));

    let mut ev1 = sub1.subscribe_events();
    let mut ev2 = sub2.subscribe_events();

    pub_coord
        .join_room(local_config(server.url()), room("fanout_room"))
        .await
        .unwrap();
    sub1.join_room(local_config(server.url()), room("fanout_room"))
        .await
        .unwrap();
    sub2.join_room(local_config(server.url()), room("fanout_room"))
        .await
        .unwrap();

    pub_coord
        .start_publish_with_options(
            VdoPublishRequest {
                room_id: room("fanout_room"),
                stream_id: "fanout_cam".to_owned(),
                label: "Fanout".to_owned(),
                channel_id: None,
                has_audio: true,
                password: None,
                preferred_codec: Some(VdoVideoCodec::Vp8),
            },
            PasswordMode::Default,
        )
        .await
        .unwrap();

    sub1.subscribe_with_options(
        VdoSubscribeRequest {
            room_id: room("fanout_room"),
            stream_id: "fanout_cam".to_owned(),
            password: None,
        },
        PasswordMode::Default,
    )
    .await
    .unwrap();
    sub2.subscribe_with_options(
        VdoSubscribeRequest {
            room_id: room("fanout_room"),
            stream_id: "fanout_cam".to_owned(),
            password: None,
        },
        PasswordMode::Default,
    )
    .await
    .unwrap();

    wait_stream_active(&mut ev1, "fanout_cam").await;
    wait_stream_active(&mut ev2, "fanout_cam").await;

    push_sample_burst(&pub_coord, VdoVideoCodec::Vp8, 10, true).await;
    wait_video_frames(&v1, "fanout_cam", 4).await;
    wait_video_frames(&v2, "fanout_cam", 4).await;
    wait_audio_packets(&a1, "fanout_cam", 4).await;
    wait_audio_packets(&a2, "fanout_cam", 4).await;

    // Initial track-open PLI from viewers must traverse RtcpForwarderInterceptor -> VdoKeyframeRequestSink
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if kf_sink
                .requests
                .lock()
                .unwrap()
                .iter()
                .any(|sid| sid == "fanout_cam")
            {
                return;
            }
            kf_sink.notify.notified().await;
        }
    })
    .await
    .expect("publisher should receive RTCP PLI via VdoKeyframeRequestSink");

    assert!(v1.frames.lock().unwrap().iter().any(|f| f.is_keyframe));
    assert!(v2.frames.lock().unwrap().iter().any(|f| f.is_keyframe));

    sub1.disconnect().await.unwrap();
    sub2.disconnect().await.unwrap();
    pub_coord.disconnect().await.unwrap();
    server.shutdown().await;
}

#[tokio::test]
async fn single_viewer_subscribes_to_two_publishers_simultaneously() {
    let server = SignalServer::bind("127.0.0.1:0").await.unwrap();
    let pub_a = LiveVdoCoordinator::new();
    let pub_b = LiveVdoCoordinator::new();
    let viewer = LiveVdoCoordinator::new();

    let v_sink = RecordingVideoSink::new();
    let a_sink = RecordingAudioSink::new();
    viewer.set_video_sink(Some(v_sink.clone()));
    viewer.set_audio_sink(Some(a_sink.clone()));
    let mut viewer_ev = viewer.subscribe_events();

    pub_a
        .join_room(local_config(server.url()), room("multi_room"))
        .await
        .unwrap();
    pub_b
        .join_room(local_config(server.url()), room("multi_room"))
        .await
        .unwrap();
    viewer
        .join_room(local_config(server.url()), room("multi_room"))
        .await
        .unwrap();

    pub_a
        .start_publish_with_options(
            VdoPublishRequest {
                room_id: room("multi_room"),
                stream_id: "cam_a".to_owned(),
                label: "Cam A".to_owned(),
                channel_id: None,
                has_audio: false,
                password: None,
                preferred_codec: Some(VdoVideoCodec::H264),
            },
            PasswordMode::Default,
        )
        .await
        .unwrap();
    pub_b
        .start_publish_with_options(
            VdoPublishRequest {
                room_id: room("multi_room"),
                stream_id: "cam_b".to_owned(),
                label: "Cam B".to_owned(),
                channel_id: None,
                has_audio: true,
                password: None,
                preferred_codec: Some(VdoVideoCodec::Vp8),
            },
            PasswordMode::Default,
        )
        .await
        .unwrap();

    viewer
        .subscribe_with_options(
            VdoSubscribeRequest {
                room_id: room("multi_room"),
                stream_id: "cam_a".to_owned(),
                password: None,
            },
            PasswordMode::Default,
        )
        .await
        .unwrap();
    viewer
        .subscribe_with_options(
            VdoSubscribeRequest {
                room_id: room("multi_room"),
                stream_id: "cam_b".to_owned(),
                password: None,
            },
            PasswordMode::Default,
        )
        .await
        .unwrap();

    let (mut active_a, mut active_b) = (false, false);
    tokio::time::timeout(Duration::from_secs(10), async {
        while !(active_a && active_b) {
            if let Ok(emumble_vdo::VdoCoordinatorEvent::StreamUpdated(info)) =
                viewer_ev.recv().await
                && info.state == emumble_vdo::VdoStreamState::Active
            {
                if info.stream_id == "cam_a" {
                    active_a = true;
                } else if info.stream_id == "cam_b" {
                    active_b = true;
                }
            }
        }
    })
    .await
    .expect("both cam_a and cam_b should become Active");

    tokio::join!(
        push_sample_burst(&pub_a, VdoVideoCodec::H264, 8, false),
        push_sample_burst(&pub_b, VdoVideoCodec::Vp8, 8, true),
    );

    wait_video_frames(&v_sink, "cam_a", 3).await;
    wait_video_frames(&v_sink, "cam_b", 3).await;
    wait_audio_packets(&a_sink, "cam_b", 3).await;

    viewer.disconnect().await.unwrap();
    pub_a.disconnect().await.unwrap();
    pub_b.disconnect().await.unwrap();
    server.shutdown().await;
}
