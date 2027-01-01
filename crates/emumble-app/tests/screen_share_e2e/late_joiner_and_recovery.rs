use std::time::Duration;

use emumble_app::state::UiAction;
use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use emumble_core::events::{VdoChannelSwitchPolicy, VdoPublishStartDto, VdoVideoCodecDto};
use emumble_core::{BackendCommand, VdoStreamStateDto};
use emumble_vdo::protocol::sanitize::PasswordMode;

use crate::harness::{CHANNEL_ID, Peer, WAIT_TIMEOUT, start_strict_server, wait_until};

#[test]
fn late_joiner_receives_h264_sps_pps_idr_and_decodes_nonempty_rgba() {
    let (rt, server, sig_cfg) = start_strict_server();
    let mut alice = Peer::new(1, sig_cfg.clone(), true);
    let mut bob = Peer::new(2, sig_cfg, true);

    let dto = VdoPublishStartDto {
        source_id: "mock-monitor-0".to_owned(),
        label: "H264 Late Join".to_owned(),
        channel_id: Some(CHANNEL_ID),
        preset: VdoPreset::P720_30,
        encoder: VdoEncoderPreference::Software,
        codec: Some(VdoVideoCodecDto::H264),
        include_system_audio: false,
        password: None,
        no_password: true,
        include_password_in_invite: false,
        channel_switch_policy: VdoChannelSwitchPolicy::TearDown,
    };
    alice
        .handle
        .send_command(BackendCommand::StartScreenShare(dto))
        .expect("start H264 share");
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.active_local_stream_id().is_some()
    }));

    // Encode 16 distinct non-black frames before Bob subscribes.
    for i in 1u8..=16 {
        alice.push_video_frame(320, 240, [i.wrapping_mul(13), i.wrapping_mul(29), 210, 255]);
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(150));

    let sid = alice.relay_start_to(&bob, true, &PasswordMode::Disabled);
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
        bob.drain();
        bob.ui
            .vdo_streams
            .get(&sid)
            .is_some_and(|info| info.state == VdoStreamStateDto::Active)
    }));

    // Feed subsequent frames while PLI triggers a fresh SPS+PPS+IDR keyframe.
    assert!(
        wait_until(WAIT_TIMEOUT, || {
            alice.push_video_frame(320, 240, [0x20, 0xb0, 0xf0, 0xff]);
            std::thread::sleep(Duration::from_millis(30));
            bob.drain();
            bob.services.vdo_frames.latest(&sid).is_some() && bob.presenter.pixels(&sid).is_some()
        }),
        "late-joining Bob should decode H264 RGBA8 frames"
    );

    let decoded = bob
        .services
        .vdo_frames
        .latest(&sid)
        .expect("decoded frame present");
    // VdoPreset::P720_30 scales encoded H.264 output to 1280x720.
    assert_eq!((decoded.width, decoded.height), (1280, 720));
    assert!(
        decoded
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 16 || px[1] > 16 || px[2] > 16),
        "decoded RGBA8 frame should contain non-empty color pixels"
    );

    let elements = bob.render_elements();
    let frame_key = format!("video-frame-{sid}");
    assert!(
        elements
            .iter()
            .any(|el| el.key.as_deref() == Some(&frame_key)),
        "Rune stage should render {frame_key}"
    );

    alice.shutdown();
    bob.shutdown();
    rt.block_on(server.shutdown());
}
