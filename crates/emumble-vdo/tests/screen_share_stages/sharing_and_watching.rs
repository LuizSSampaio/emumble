use emumble_vdo::protocol::sanitize::PasswordMode;
use emumble_vdo::signal_server::SignalServer;
use emumble_vdo::{LiveVdoCoordinator, VdoCoordinator, VdoVideoCodec};

use crate::helpers::{
    AudioSink, VideoSink, local_config, pub_req, push_burst, room, sub_req, wait_active,
    wait_audio, wait_video,
};

#[tokio::test]
async fn share_first_then_watch_across_different_rooms_codecs_and_passwords() {
    let server = SignalServer::bind_strict("127.0.0.1:0").await.unwrap();
    let cfg = local_config(server.url());
    let alice = LiveVdoCoordinator::new();
    let bob = LiveVdoCoordinator::new();

    let alice_v = VideoSink::new();
    let alice_a = AudioSink::new();
    let bob_v = VideoSink::new();
    let bob_a = AudioSink::new();
    alice.set_video_sink(Some(alice_v.clone()));
    alice.set_audio_sink(Some(alice_a.clone()));
    bob.set_video_sink(Some(bob_v.clone()));
    bob.set_audio_sink(Some(bob_a.clone()));

    let mut alice_ev = alice.subscribe_events();
    let mut bob_ev = bob.subscribe_events();

    // Stage 1: Alice shares (H264, Disabled, room_a), Bob watches.
    alice
        .start_publish_with_config(
            cfg.clone(),
            pub_req("room_a", "alice_cam", VdoVideoCodec::H264, true, None),
            PasswordMode::Disabled,
        )
        .await
        .unwrap();
    bob.subscribe_with_config(
        cfg.clone(),
        sub_req("room_a", "alice_cam", None),
        Some(room("room_a")),
        PasswordMode::Disabled,
    )
    .await
    .unwrap();
    wait_active(&mut bob_ev, "alice_cam").await;
    push_burst(&alice, VdoVideoCodec::H264, 6, true).await;
    wait_video(&bob_v, "alice_cam", 2).await;
    wait_audio(&bob_a, "alice_cam", 2).await;

    // Stage 2: Bob also shares (VP8, Custom, room_b), Alice watches without losing her share.
    let bob_pw = PasswordMode::Custom("bob_secret".into());
    bob.start_publish_with_config(
        cfg.clone(),
        pub_req(
            "room_b",
            "bob_cam",
            VdoVideoCodec::Vp8,
            true,
            Some("bob_secret"),
        ),
        bob_pw.clone(),
    )
    .await
    .unwrap();
    alice
        .subscribe_with_config(
            cfg,
            sub_req("room_b", "bob_cam", Some("bob_secret")),
            Some(room("room_b")),
            bob_pw,
        )
        .await
        .unwrap();
    wait_active(&mut alice_ev, "bob_cam").await;

    let bob_before = bob_v.count_for("alice_cam");
    tokio::join!(
        push_burst(&alice, VdoVideoCodec::H264, 6, true),
        push_burst(&bob, VdoVideoCodec::Vp8, 6, true),
    );
    wait_video(&bob_v, "alice_cam", bob_before + 2).await;
    wait_video(&alice_v, "bob_cam", 2).await;
    wait_audio(&alice_a, "bob_cam", 2).await;

    alice.disconnect().await.unwrap();
    bob.disconnect().await.unwrap();
    server.shutdown().await;
}

#[tokio::test]
async fn watch_first_then_share_stop_restart_and_rewatch_isolation() {
    let server = SignalServer::bind_strict("127.0.0.1:0").await.unwrap();
    let cfg = local_config(server.url());
    let alice = LiveVdoCoordinator::new();
    let bob = LiveVdoCoordinator::new();

    let alice_v = VideoSink::new();
    let bob_v = VideoSink::new();
    alice.set_video_sink(Some(alice_v.clone()));
    bob.set_video_sink(Some(bob_v.clone()));
    let mut alice_ev = alice.subscribe_events();
    let mut bob_ev = bob.subscribe_events();

    // Watch first: Bob shares, Alice watches.
    bob.start_publish_with_config(
        cfg.clone(),
        pub_req("shared_room", "bob_feed", VdoVideoCodec::Vp8, false, None),
        PasswordMode::Default,
    )
    .await
    .unwrap();
    alice
        .subscribe_with_config(
            cfg.clone(),
            sub_req("shared_room", "bob_feed", None),
            Some(room("shared_room")),
            PasswordMode::Default,
        )
        .await
        .unwrap();
    wait_active(&mut alice_ev, "bob_feed").await;
    push_burst(&bob, VdoVideoCodec::Vp8, 6, false).await;
    wait_video(&alice_v, "bob_feed", 2).await;

    // Then share: Alice starts sharing, Bob watches.
    alice
        .start_publish_with_config(
            cfg.clone(),
            pub_req(
                "shared_room",
                "alice_feed_1",
                VdoVideoCodec::H264,
                false,
                None,
            ),
            PasswordMode::Disabled,
        )
        .await
        .unwrap();
    bob.subscribe_with_config(
        cfg.clone(),
        sub_req("shared_room", "alice_feed_1", None),
        Some(room("shared_room")),
        PasswordMode::Disabled,
    )
    .await
    .unwrap();
    wait_active(&mut bob_ev, "alice_feed_1").await;

    // Stop Alice's share -> Alice's watch of Bob stays alive.
    alice.stop_publish("alice_feed_1".to_owned()).await.unwrap();
    let alice_before = alice_v.count_for("bob_feed");
    push_burst(&bob, VdoVideoCodec::Vp8, 6, false).await;
    wait_video(&alice_v, "bob_feed", alice_before + 2).await;

    // Restart Alice's share with new streamID (strict server rejects reusing socket).
    alice
        .start_publish_with_config(
            cfg.clone(),
            pub_req(
                "shared_room",
                "alice_feed_2",
                VdoVideoCodec::H264,
                false,
                None,
            ),
            PasswordMode::Disabled,
        )
        .await
        .unwrap();
    bob.subscribe_with_config(
        cfg.clone(),
        sub_req("shared_room", "alice_feed_2", None),
        Some(room("shared_room")),
        PasswordMode::Disabled,
    )
    .await
    .unwrap();
    wait_active(&mut bob_ev, "alice_feed_2").await;
    push_burst(&alice, VdoVideoCodec::H264, 6, false).await;
    wait_video(&bob_v, "alice_feed_2", 2).await;

    // Alice stops watching Bob -> Alice's share stays alive; then re-watches Bob.
    alice.unsubscribe("bob_feed".to_owned()).await.unwrap();
    let bob_before = bob_v.count_for("alice_feed_2");
    push_burst(&alice, VdoVideoCodec::H264, 6, false).await;
    wait_video(&bob_v, "alice_feed_2", bob_before + 2).await;

    alice
        .subscribe_with_config(
            cfg,
            sub_req("shared_room", "bob_feed", None),
            Some(room("shared_room")),
            PasswordMode::Default,
        )
        .await
        .unwrap();
    wait_active(&mut alice_ev, "bob_feed").await;
    let alice_before = alice_v.count_for("bob_feed");
    push_burst(&bob, VdoVideoCodec::Vp8, 6, false).await;
    wait_video(&alice_v, "bob_feed", alice_before + 2).await;

    alice.disconnect().await.unwrap();
    bob.disconnect().await.unwrap();
    server.shutdown().await;
}
