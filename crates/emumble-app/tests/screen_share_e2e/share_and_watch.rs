use std::time::Duration;

use emumble_app::state::UiAction;
use emumble_core::VdoStreamStateDto;
use emumble_vdo::protocol::crypto::hash_stream_id_for_mode;
use emumble_vdo::protocol::sanitize::{DEFAULT_SALT, PasswordMode};

use crate::harness::{CHANNEL_ID, Peer, WAIT_TIMEOUT, start_strict_server, wait_until};

fn start_share_via_ui(peer: &mut Peer, include_audio: bool, password: Option<&str>) {
    peer.ui.dispatch(UiAction::OpenSharePicker);
    peer.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        peer.drain();
        !peer.ui.share_picker.sources.is_empty()
    }));
    let first_id = peer.ui.share_picker.sources[0].id.clone();
    peer.ui.dispatch(UiAction::SelectShareSource(first_id));
    if peer.ui.share_picker.include_system_audio != include_audio {
        peer.ui.dispatch(UiAction::ToggleShareSystemAudio);
    }
    if let Some(pw) = password {
        peer.ui.dispatch(UiAction::SetSharePassword(pw.to_owned()));
    }
    assert!(peer.ui.dispatch(UiAction::StartSharing));
    peer.send_pending();
}

#[test]
fn share_watch_stop_rewatch_and_locked_plain_fallback() {
    let (rt, server, sig_cfg) = start_strict_server();
    let mut alice = Peer::new(1, sig_cfg.clone(), true);
    let mut bob = Peer::new(2, sig_cfg, false);

    // Stage 1: passwordless share with HTML announcement -> watch -> RGBA8 + audio + Rune stage.
    start_share_via_ui(&mut alice, true, None);
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.active_local_stream_id().is_some()
    }));
    let sid1 = alice.relay_start_to(&bob, true, &PasswordMode::Disabled);
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui
            .vdo_channel_streams
            .get(&CHANNEL_ID)
            .is_some_and(|list| list.iter().any(|s| s.stream_id == sid1))
    }));

    bob.ui.dispatch(UiAction::WatchStream {
        stream_id: sid1.clone(),
        password: None,
    });
    bob.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui
            .vdo_streams
            .get(&sid1)
            .is_some_and(|info| info.state == VdoStreamStateDto::Active)
    }));

    let mut bob_audio_peak = 0.0f32;
    assert!(
        wait_until(WAIT_TIMEOUT, || {
            alice.push_video_frame(320, 240, [0x20, 0x90, 0xf0, 0xff]);
            alice.push_audio_chunk();
            std::thread::sleep(Duration::from_millis(25));
            bob.drain();
            bob_audio_peak = bob_audio_peak.max(bob.pull_audio_peak(&sid1));
            bob.services.vdo_frames.latest(&sid1).is_some()
                && bob.presenter.pixels(&sid1).is_some()
                && bob.ui.vdo_frames.contains_key(&sid1)
                && bob_audio_peak > 0.001
        }),
        "Bob should decode RGBA8 video frames and pull non-zero Opus audio"
    );

    let elements = bob.render_elements();
    let frame_key = format!("video-frame-{sid1}");
    let res_key = format!("stream-resolution-{sid1}");
    assert!(
        elements
            .iter()
            .any(|el| el.key.as_deref() == Some(&frame_key)),
        "Rune stage should render {frame_key}"
    );
    let res_idx = elements
        .iter()
        .position(|el| el.key.as_deref() == Some(&res_key))
        .expect("resolution badge should render");
    let res_text = elements[res_idx..]
        .iter()
        .take(3)
        .find_map(|el| el.text.as_deref())
        .unwrap_or_default();
    assert!(
        !res_text.is_empty() && !res_text.contains("0x0") && res_text.contains('x'),
        "resolution badge must show real dims, got {res_text:?}"
    );

    // Stage 2: Stop Watching keeps card and evicts presenter frame; re-watching succeeds.
    bob.ui.dispatch(UiAction::StopWatchingStream(sid1.clone()));
    bob.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.services.vdo_frames.latest(&sid1).is_none()
            && bob.presenter.pixels(&sid1).is_none()
            && bob
                .ui
                .vdo_channel_streams
                .get(&CHANNEL_ID)
                .is_some_and(|list| list.iter().any(|s| s.stream_id == sid1))
    }));

    bob.ui.dispatch(UiAction::WatchStream {
        stream_id: sid1.clone(),
        password: None,
    });
    bob.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.push_video_frame(320, 240, [0x40, 0xc0, 0x40, 0xff]);
        std::thread::sleep(Duration::from_millis(25));
        bob.drain();
        bob.presenter.pixels(&sid1).is_some()
    }));

    // Stage 3: Stop Sharing cleans both peers; 2nd password-protected share succeeds on strict server.
    alice.ui.dispatch(UiAction::StopSharing);
    alice.send_pending();
    alice.relay_stop_to(&bob, &sid1, "Screen Share", true);
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        bob.drain();
        alice.active_local_stream_id().is_none()
            && bob
                .ui
                .vdo_channel_streams
                .get(&CHANNEL_ID)
                .is_none_or(|list| list.iter().all(|s| s.stream_id != sid1))
    }));

    // Stage 4: Locked stream announced with plain-text fallback (allow_html = false).
    start_share_via_ui(&mut alice, true, Some("secret_pw"));
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.active_local_stream_id().is_some()
    }));
    let sid2 = alice.relay_start_to(&bob, false, &PasswordMode::Custom("secret_pw".to_owned()));
    assert_ne!(sid1, sid2);
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui
            .vdo_channel_streams
            .get(&CHANNEL_ID)
            .is_some_and(|list| {
                list.iter()
                    .any(|s| s.stream_id == sid2 && s.password_protected)
            })
    }));

    bob.ui.dispatch(UiAction::WatchStream {
        stream_id: sid2.clone(),
        password: None,
    });
    bob.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui.vdo_password_prompt_stream.as_deref() == Some(sid2.as_str())
    }));

    let obs_before = server.observed_messages().len();
    let wrong_hash = hash_stream_id_for_mode(
        &sid2,
        &PasswordMode::Custom("wrong".to_owned()),
        DEFAULT_SALT,
    );
    bob.ui.dispatch(UiAction::SubmitStreamPassword {
        stream_id: sid2.clone(),
        password: "wrong".to_owned(),
    });
    bob.send_pending();
    assert!(
        wait_until(WAIT_TIMEOUT, || {
            bob.drain();
            let saw_play = server.observed_messages()[obs_before..].iter().any(|m| {
                m.get("request").and_then(|v| v.as_str()) == Some("play")
                    && m.get("streamID").and_then(|v| v.as_str()) == Some(wrong_hash.as_str())
            });
            saw_play
                && bob
                    .ui
                    .vdo_streams
                    .get(&sid2)
                    .is_some_and(|info| info.state == VdoStreamStateDto::Negotiating)
        }),
        "wrong-password play request must reach strict signal server"
    );
    for _ in 0..12 {
        alice.push_video_frame(320, 240, [0x10, 0x10, 0xe0, 0xff]);
        std::thread::sleep(Duration::from_millis(25));
        bob.drain();
    }
    assert!(
        bob.ui
            .vdo_streams
            .get(&sid2)
            .is_some_and(|info| info.state == VdoStreamStateDto::Negotiating),
        "wrong password must remain Negotiating and never activate locked stream"
    );
    assert!(bob.services.vdo_frames.latest(&sid2).is_none());
    assert!(
        server.observed_messages()[obs_before..]
            .iter()
            .all(|m| m.get("description").is_none()),
        "wrong password must not trigger SDP negotiation"
    );

    bob.ui.dispatch(UiAction::SubmitStreamPassword {
        stream_id: sid2.clone(),
        password: "secret_pw".to_owned(),
    });
    bob.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui
            .vdo_streams
            .get(&sid2)
            .is_some_and(|info| info.state == VdoStreamStateDto::Active)
    }));
    let mut unlocked_audio_peak = 0.0f32;
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.push_video_frame(320, 240, [0xe0, 0x70, 0x20, 0xff]);
        alice.push_audio_chunk();
        std::thread::sleep(Duration::from_millis(25));
        bob.drain();
        unlocked_audio_peak = unlocked_audio_peak.max(bob.pull_audio_peak(&sid2));
        bob.presenter.pixels(&sid2).is_some() && unlocked_audio_peak > 0.001
    }));

    alice.shutdown();
    bob.shutdown();
    rt.block_on(server.shutdown());
}
