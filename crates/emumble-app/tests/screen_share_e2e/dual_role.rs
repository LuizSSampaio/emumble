use std::time::Duration;

use emumble_app::state::UiAction;
use emumble_audio::AuxiliaryAudioTrack;
use emumble_core::VdoStreamStateDto;
use emumble_vdo::protocol::sanitize::PasswordMode;

use crate::harness::{CHANNEL_ID, Peer, WAIT_TIMEOUT, start_strict_server, wait_until};

fn start_share(peer: &mut Peer, password: Option<&str>) {
    peer.ui.dispatch(UiAction::OpenSharePicker);
    peer.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        peer.drain();
        !peer.ui.share_picker.sources.is_empty()
    }));
    let src = peer.ui.share_picker.sources[0].id.clone();
    peer.ui.dispatch(UiAction::SelectShareSource(src));
    if !peer.ui.share_picker.include_system_audio {
        peer.ui.dispatch(UiAction::ToggleShareSystemAudio);
    }
    if let Some(pw) = password {
        peer.ui.dispatch(UiAction::SetSharePassword(pw.to_owned()));
    }
    assert!(peer.ui.dispatch(UiAction::StartSharing));
    peer.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        peer.drain();
        peer.active_local_stream_id().is_some()
    }));
}

#[test]
fn sharing_plus_watching_simultaneous_with_outbound_mute_isolation() {
    let (rt, server, sig_cfg) = start_strict_server();
    let mut alice = Peer::new(1, sig_cfg.clone(), true);
    let mut bob = Peer::new(2, sig_cfg, true);

    start_share(&mut alice, None);
    let alice_sid = alice.relay_start_to(&bob, true, &PasswordMode::Disabled);
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui
            .vdo_channel_streams
            .get(&CHANNEL_ID)
            .is_some_and(|list| list.iter().any(|s| s.stream_id == alice_sid))
    }));
    bob.ui.dispatch(UiAction::WatchStream {
        stream_id: alice_sid.clone(),
        password: None,
    });
    bob.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui
            .vdo_streams
            .get(&alice_sid)
            .is_some_and(|i| i.state == VdoStreamStateDto::Active)
    }));

    start_share(&mut bob, None);
    let bob_sid = bob.relay_start_to(&alice, true, &PasswordMode::Disabled);
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice
            .ui
            .vdo_channel_streams
            .get(&CHANNEL_ID)
            .is_some_and(|list| list.iter().any(|s| s.stream_id == bob_sid))
    }));
    alice.ui.dispatch(UiAction::WatchStream {
        stream_id: bob_sid.clone(),
        password: None,
    });
    alice.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice
            .ui
            .vdo_streams
            .get(&bob_sid)
            .is_some_and(|i| i.state == VdoStreamStateDto::Active)
    }));

    let mut alice_peak = 0.0f32;
    let mut bob_peak = 0.0f32;
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.push_video_frame(320, 240, [0x10, 0xd0, 0x20, 0xff]);
        bob.push_video_frame(320, 240, [0xd0, 0x20, 0x10, 0xff]);
        alice.push_audio_chunk();
        bob.push_audio_chunk();
        std::thread::sleep(Duration::from_millis(25));
        alice.drain();
        bob.drain();
        alice_peak = alice_peak.max(alice.pull_audio_peak(&bob_sid));
        bob_peak = bob_peak.max(bob.pull_audio_peak(&alice_sid));
        alice.presenter.pixels(&bob_sid).is_some()
            && bob.presenter.pixels(&alice_sid).is_some()
            && alice_peak > 0.001
            && bob_peak > 0.001
    }));

    // Mute Alice's outbound share audio; her watched audio track for Bob must stay unmuted
    // and Bob's pulled audio for Alice should drop to silence once buffered packets drain.
    alice.ui.dispatch(UiAction::ToggleShareAudioMute);
    alice.send_pending();
    assert!(alice.ui.stage.share_audio_muted);
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.services.live_media.loopback_status().muted
    }));
    let bob_track = alice
        .services
        .vdo_audio
        .aux_track(&bob_sid)
        .expect("alice aux track for bob");
    assert!(!bob_track.is_muted(), "watched audio must stay unmuted");
    let mut post_mute_peak = 0.0f32;
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.push_audio_chunk();
        std::thread::sleep(Duration::from_millis(25));
        post_mute_peak = post_mute_peak.max(alice.pull_audio_peak(&bob_sid));
        post_mute_peak > 0.001
    }));
    for _ in 0..8 {
        alice.push_audio_chunk();
        std::thread::sleep(Duration::from_millis(25));
        let _ = bob.pull_audio_stats(&alice_sid);
    }
    let mut decoded_samples = 0usize;
    let mut max_post_mute_peak = 0.0f32;
    assert!(
        wait_until(WAIT_TIMEOUT, || {
            alice.push_audio_chunk();
            std::thread::sleep(Duration::from_millis(25));
            let (n, peak) = bob.pull_audio_stats(&alice_sid);
            if n > 0 {
                decoded_samples += n;
                max_post_mute_peak = max_post_mute_peak.max(peak);
            }
            decoded_samples >= 3 * 1920
        }),
        "Bob should decode >= 60ms of post-mute audio samples (got {decoded_samples})"
    );
    assert!(
        max_post_mute_peak < 0.005,
        "Bob should receive silence after Alice mutes outbound share audio, got peak {max_post_mute_peak}"
    );

    alice.shutdown();
    bob.shutdown();
    rt.block_on(server.shutdown());
}

#[test]
fn watching_and_sharing_stop_restart_and_portal_close() {
    let (rt, server, sig_cfg) = start_strict_server();
    let mut alice = Peer::new(1, sig_cfg.clone(), true);
    let mut bob = Peer::new(2, sig_cfg, true);

    // Bob shares locked -> Alice unlocks and watches.
    start_share(&mut bob, Some("bob_pw"));
    let bob_sid = bob.relay_start_to(&alice, true, &PasswordMode::Custom("bob_pw".to_owned()));
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice
            .ui
            .vdo_channel_streams
            .get(&CHANNEL_ID)
            .is_some_and(|list| list.iter().any(|s| s.stream_id == bob_sid))
    }));
    alice.ui.dispatch(UiAction::SubmitStreamPassword {
        stream_id: bob_sid.clone(),
        password: "bob_pw".to_owned(),
    });
    alice.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.push_video_frame(320, 240, [0x30, 0x80, 0xe0, 0xff]);
        std::thread::sleep(Duration::from_millis(25));
        alice.drain();
        alice.presenter.pixels(&bob_sid).is_some()
    }));

    // Alice starts her own passwordless share -> Bob watches Alice.
    start_share(&mut alice, None);
    let alice_sid1 = alice.relay_start_to(&bob, true, &PasswordMode::Disabled);
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui
            .vdo_channel_streams
            .get(&CHANNEL_ID)
            .is_some_and(|list| list.iter().any(|s| s.stream_id == alice_sid1))
    }));
    bob.ui.dispatch(UiAction::WatchStream {
        stream_id: alice_sid1.clone(),
        password: None,
    });
    bob.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.push_video_frame(320, 240, [0xe0, 0x30, 0x90, 0xff]);
        std::thread::sleep(Duration::from_millis(25));
        bob.drain();
        bob.presenter.pixels(&alice_sid1).is_some()
    }));

    // Alice stops share -> Alice's watch of Bob stays live and receives new frames.
    alice.ui.dispatch(UiAction::StopSharing);
    alice.send_pending();
    alice.relay_stop_to(&bob, &alice_sid1, "Screen Share", true);
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.active_local_stream_id().is_none()
    }));
    let seq_before = alice.ui.vdo_frames.get(&bob_sid).map_or(0, |f| f.seq);
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.push_video_frame(320, 240, [0x40, 0xf0, 0x80, 0xff]);
        std::thread::sleep(Duration::from_millis(25));
        alice.drain();
        alice
            .ui
            .vdo_frames
            .get(&bob_sid)
            .is_some_and(|f| f.seq > seq_before)
    }));

    // Alice restarts share -> Bob watches new share -> portal closed stops Alice's share only.
    start_share(&mut alice, None);
    let alice_sid2 = alice.relay_start_to(&bob, true, &PasswordMode::Disabled);
    assert_ne!(alice_sid1, alice_sid2);
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui
            .vdo_channel_streams
            .get(&CHANNEL_ID)
            .is_some_and(|list| list.iter().any(|s| s.stream_id == alice_sid2))
    }));
    bob.ui.dispatch(UiAction::WatchStream {
        stream_id: alice_sid2.clone(),
        password: None,
    });
    bob.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.push_video_frame(320, 240, [0xf0, 0xd0, 0x20, 0xff]);
        std::thread::sleep(Duration::from_millis(25));
        bob.drain();
        bob.presenter.pixels(&alice_sid2).is_some()
    }));

    assert!(alice.cap.simulate_portal_closed("portal closed"));
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.active_local_stream_id().is_none()
    }));
    let seq_before = alice.ui.vdo_frames.get(&bob_sid).map_or(0, |f| f.seq);
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.push_video_frame(320, 240, [0x90, 0x20, 0xf0, 0xff]);
        std::thread::sleep(Duration::from_millis(25));
        alice.drain();
        alice
            .ui
            .vdo_frames
            .get(&bob_sid)
            .is_some_and(|f| f.seq > seq_before)
    }));

    alice.shutdown();
    bob.shutdown();
    rt.block_on(server.shutdown());
}
