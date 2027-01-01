use std::time::Duration;

use emumble_vdo::protocol::sanitize::PasswordMode;
use emumble_vdo::signal_server::SignalServer;
use emumble_vdo::{LiveVdoCoordinator, VdoCoordinator, VdoVideoCodec};

use crate::helpers::{
    KeyframeSink, VideoSink, h264_frame, local_config, pub_req, room, sub_req, wait_active,
    wait_video,
};

#[tokio::test]
async fn late_joiner_triggers_keyframe_request_and_receives_keyframe() {
    let server = SignalServer::bind_strict("127.0.0.1:0").await.unwrap();
    let cfg = local_config(server.url());
    let pub_coord = LiveVdoCoordinator::new();
    let kf_sink = KeyframeSink::new();
    pub_coord.set_keyframe_sink(Some(kf_sink.clone()));

    pub_coord
        .start_publish_with_config(
            cfg.clone(),
            pub_req("late_room", "late_h264", VdoVideoCodec::H264, false, None),
            PasswordMode::Default,
        )
        .await
        .unwrap();

    // Publisher sends initial IDR + P-frames before any viewer joins.
    for i in 0..10u64 {
        pub_coord
            .push_video_frame(h264_frame(i * 33_333, i == 0))
            .unwrap();
    }

    let sub_coord = LiveVdoCoordinator::new();
    let v_sink = VideoSink::new();
    sub_coord.set_video_sink(Some(v_sink.clone()));
    let mut sub_ev = sub_coord.subscribe_events();

    sub_coord
        .subscribe_with_config(
            cfg,
            sub_req("late_room", "late_h264", None),
            Some(room("late_room")),
            PasswordMode::Default,
        )
        .await
        .unwrap();
    wait_active(&mut sub_ev, "late_h264").await;

    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let notified = kf_sink.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if kf_sink.count_for("late_h264") >= 1 {
                return;
            }
            notified.await;
        }
    })
    .await
    .expect("publisher should receive keyframe request for late-joining viewer");

    // Responding to the keyframe request delivers a decodable keyframe + subsequent frames.
    pub_coord
        .push_video_frame(h264_frame(400_000, true))
        .unwrap();
    for i in 1..6u64 {
        pub_coord
            .push_video_frame(h264_frame(400_000 + i * 33_333, false))
            .unwrap();
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    wait_video(&v_sink, "late_h264", 3).await;
    assert!(v_sink.keyframe_count_for("late_h264") >= 1);

    // Explicit local decoder keyframe request triggers another PLI toward publisher.
    // Let startup PLI feedback settle and PLI_GAP_COOLDOWN elapse before recording baseline.
    tokio::time::sleep(Duration::from_millis(350)).await;
    let before = kf_sink.count_for("late_h264");
    sub_coord.request_remote_keyframe("late_h264");
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let notified = kf_sink.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if kf_sink.count_for("late_h264") > before {
                return;
            }
            notified.await;
        }
    })
    .await
    .expect("request_remote_keyframe should trigger publisher PLI");

    sub_coord.disconnect().await.unwrap();
    pub_coord.disconnect().await.unwrap();
    server.shutdown().await;
}
