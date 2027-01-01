use std::time::Duration;

use emumble_app::state::UiAction;
use emumble_core::VdoStreamStateDto;
use emumble_vdo::protocol::sanitize::PasswordMode;

use crate::harness::{CHANNEL_ID, Peer, WAIT_TIMEOUT, start_strict_server, wait_until};

fn start_share_via_ui(peer: &mut Peer) {
    peer.ui.dispatch(UiAction::BeginScreenShare);
    peer.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        peer.drain();
        !peer.ui.share_picker.sources.is_empty()
    }));
    let first_id = peer.ui.share_picker.sources[0].id.clone();
    peer.ui.dispatch(UiAction::SelectShareSource(first_id));
    assert!(peer.ui.dispatch(UiAction::StartSharing));
    peer.send_pending();
}

#[test]
fn sharer_preview_pause_and_background_auto_pause_do_not_interrupt_viewers() {
    let (rt, server, sig_cfg) = start_strict_server();
    let mut alice = Peer::new(1, sig_cfg.clone(), true);
    let mut bob = Peer::new(2, sig_cfg, true);

    start_share_via_ui(&mut alice);
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.active_local_stream_id().is_some()
    }));
    let sid = alice.relay_start_to(&bob, true, &PasswordMode::Disabled);

    // Local preview frames arrive on Alice even before Bob watches.
    assert!(
        wait_until(WAIT_TIMEOUT, || {
            alice.push_video_frame(320, 240, [0x20, 0x80, 0xe0, 0xff]);
            std::thread::sleep(Duration::from_millis(35));
            alice.drain();
            alice.services.vdo_frames.latest(&sid).is_some()
                && alice.presenter.pixels(&sid).is_some()
                && alice.ui.vdo_frames.contains_key(&sid)
        }),
        "Alice should receive local preview frames before any viewer joins"
    );
    let frame_key = format!("video-frame-{sid}");
    assert!(
        alice
            .render_elements()
            .iter()
            .any(|el| el.key.as_deref() == Some(&frame_key))
    );

    // Bob watches Alice.
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui
            .vdo_channel_streams
            .get(&CHANNEL_ID)
            .is_some_and(|list| list.iter().any(|s| s.stream_id == sid))
    }));
    bob.ui.dispatch(UiAction::WatchStream {
        stream_id: sid.clone(),
        password: None,
    });
    bob.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.push_video_frame(320, 240, [0x20, 0x80, 0xe0, 0xff]);
        std::thread::sleep(Duration::from_millis(35));
        alice.drain();
        bob.drain();
        bob.ui
            .vdo_streams
            .get(&sid)
            .is_some_and(|info| info.state == VdoStreamStateDto::Active)
            && bob.presenter.pixels(&sid).is_some()
            && bob.ui.vdo_frames.contains_key(&sid)
    }));

    // Manual pause stops Alice's preview updates while Bob keeps receiving frames.
    assert!(alice.ui.dispatch(UiAction::ToggleLocalPreviewPaused));
    alice.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.services.vdo_media.is_local_preview_paused()
    }));
    let bob_seq_before = bob.ui.vdo_frames.get(&sid).map_or(0, |f| f.seq);
    assert!(
        wait_until(WAIT_TIMEOUT, || {
            alice.push_video_frame(320, 240, [0xe0, 0x40, 0x20, 0xff]);
            std::thread::sleep(Duration::from_millis(35));
            alice.drain();
            bob.drain();
            bob.ui
                .vdo_frames
                .get(&sid)
                .is_some_and(|f| f.seq >= bob_seq_before + 2)
        }),
        "Bob must keep receiving frames while Alice's preview is paused"
    );
    let paused_frame = alice
        .services
        .vdo_frames
        .latest(&sid)
        .expect("pre-pause preview frame");
    assert_eq!(&paused_frame.rgba8[..4], &[0xe0, 0x80, 0x20, 0xff]);
    assert!(
        alice
            .ui
            .vdo_frames
            .get(&sid)
            .is_some_and(|f| f.pts_us <= paused_frame.pts_us)
    );
    let paused_key = format!("video-frame-paused-{sid}");
    assert!(
        alice
            .render_elements()
            .iter()
            .any(|el| el.key.as_deref() == Some(&paused_key))
    );

    // Resume preview -> Alice's local preview advances again.
    assert!(alice.ui.dispatch(UiAction::ToggleLocalPreviewPaused));
    alice.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        !alice.services.vdo_media.is_local_preview_paused()
    }));
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.push_video_frame(320, 240, [0x20, 0xd0, 0x40, 0xff]);
        std::thread::sleep(Duration::from_millis(35));
        alice.drain();
        alice
            .services
            .vdo_frames
            .latest(&sid)
            .is_some_and(|f| f.rgba8[..4] == [0x40, 0xd0, 0x20, 0xff])
            && alice
                .ui
                .vdo_frames
                .get(&sid)
                .is_some_and(|f| f.pts_us > paused_frame.pts_us)
    }));

    // Background auto-pause stops Alice's preview while Bob keeps receiving frames.
    assert!(alice.ui.dispatch(UiAction::SetWindowFocused(false)));
    alice.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.services.vdo_media.is_local_preview_paused()
    }));
    let bob_seq_bg = bob.ui.vdo_frames.get(&sid).map_or(0, |f| f.seq);
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.push_video_frame(320, 240, [0x90, 0x20, 0xf0, 0xff]);
        std::thread::sleep(Duration::from_millis(35));
        alice.drain();
        bob.drain();
        bob.ui
            .vdo_frames
            .get(&sid)
            .is_some_and(|f| f.seq >= bob_seq_bg + 2)
    }));
    let bg_frame = alice
        .services
        .vdo_frames
        .latest(&sid)
        .expect("pre-background preview frame");
    assert_eq!(&bg_frame.rgba8[..4], &[0x40, 0xd0, 0x20, 0xff]);
    assert!(
        alice
            .ui
            .vdo_frames
            .get(&sid)
            .is_some_and(|f| f.pts_us <= bg_frame.pts_us)
    );

    // Returning to foreground auto-resumes preview.
    assert!(alice.ui.dispatch(UiAction::SetWindowFocused(true)));
    alice.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        !alice.services.vdo_media.is_local_preview_paused()
    }));
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.push_video_frame(320, 240, [0x30, 0xe0, 0xd0, 0xff]);
        std::thread::sleep(Duration::from_millis(35));
        alice.drain();
        alice
            .services
            .vdo_frames
            .latest(&sid)
            .is_some_and(|f| f.rgba8[..4] == [0xd0, 0xe0, 0x30, 0xff])
            && alice
                .ui
                .vdo_frames
                .get(&sid)
                .is_some_and(|f| f.pts_us > bg_frame.pts_us)
    }));

    // Stopping share cleans Alice's preview frame.
    alice.ui.dispatch(UiAction::StopSharing);
    alice.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.services.vdo_frames.latest(&sid).is_none()
    }));

    alice.shutdown();
    bob.shutdown();
    rt.block_on(server.shutdown());
}
