use std::sync::Arc;
use std::time::Duration;

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::{LiveServices, NoopShortcutHost};
use emumble_app::state::{AppState, UiAction};
use emumble_core::config::VdoPreset;
use emumble_core::{AppEvent, BackendCommand, VdoStreamStateDto};
use emumble_media::{LiveMediaPipeline, MockLoopbackHal, MockScreenCaptureHal};
use emumble_mumble::LiveMumbleConfig;
use emumble_vdo::protocol::sanitize::PasswordMode;

use crate::harness::{CHANNEL_ID, Peer, WAIT_TIMEOUT, start_strict_server, wait_until};

fn start_share_with_preset(peer: &mut Peer, preset: VdoPreset) {
    assert!(peer.ui.dispatch(UiAction::BeginScreenShare));
    assert!(peer.ui.share_picker.open);
    peer.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        peer.drain();
        !peer.ui.share_picker.sources.is_empty()
    }));
    let first_id = peer.ui.share_picker.sources[0].id.clone();
    peer.ui.dispatch(UiAction::SelectShareSource(first_id));
    peer.ui.dispatch(UiAction::SetSharePreset(preset));
    assert!(peer.ui.dispatch(UiAction::StartSharing));
    peer.send_pending();
}

#[test]
fn chosen_pre_start_quality_configures_stream_and_announces_summary() {
    let (rt, server, sig_cfg) = start_strict_server();
    let mut alice = Peer::new(1, sig_cfg.clone(), true);
    let mut bob = Peer::new(2, sig_cfg, true);

    // First share: choose 1080p60 before starting (overrides default 720p30).
    start_share_with_preset(&mut alice, VdoPreset::P1080_60);
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.active_local_stream_id().is_some()
    }));
    let alice_stream = alice
        .services
        .vdo_lifecycle
        .streams_for_channel(CHANNEL_ID)
        .into_iter()
        .find(|s| s.local_owned)
        .expect("alice active share");
    assert_eq!(alice_stream.quality_summary, "1080p60");

    let sid1 = alice.relay_start_to(&bob, true, &PasswordMode::Disabled);
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui
            .vdo_channel_streams
            .get(&CHANNEL_ID)
            .is_some_and(|list| {
                list.iter()
                    .any(|s| s.stream_id == sid1 && s.quality_summary == "1080p60")
            })
    }));

    bob.ui.dispatch(UiAction::WatchStream {
        stream_id: sid1.clone(),
        password: None,
    });
    bob.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.push_video_frame(320, 240, [0x20, 0x90, 0xf0, 0xff]);
        std::thread::sleep(Duration::from_millis(50));
        alice.drain();
        bob.drain();
        bob.ui
            .vdo_streams
            .get(&sid1)
            .is_some_and(|info| info.state == VdoStreamStateDto::Active)
            && bob.services.vdo_frames.latest(&sid1).is_some()
    }));
    let decoded1 = bob
        .services
        .vdo_frames
        .latest(&sid1)
        .expect("decoded 1080p60 frame");
    assert_eq!((decoded1.width, decoded1.height), (1920, 1080));

    // Stop first share and start a second share with Custom 3500 kbps (native dims).
    bob.ui.dispatch(UiAction::StopWatchingStream(sid1.clone()));
    bob.send_pending();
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

    start_share_with_preset(
        &mut alice,
        VdoPreset::Custom {
            bitrate_kbps: 3_500,
        },
    );
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.drain();
        alice.active_local_stream_id().is_some()
    }));
    let alice_stream2 = alice
        .services
        .vdo_lifecycle
        .streams_for_channel(CHANNEL_ID)
        .into_iter()
        .find(|s| s.local_owned)
        .expect("alice second active share");
    assert_eq!(alice_stream2.quality_summary, "3500 kbps");

    let sid2 = alice.relay_start_to(&bob, true, &PasswordMode::Disabled);
    assert!(wait_until(WAIT_TIMEOUT, || {
        bob.drain();
        bob.ui
            .vdo_channel_streams
            .get(&CHANNEL_ID)
            .is_some_and(|list| {
                list.iter()
                    .any(|s| s.stream_id == sid2 && s.quality_summary == "3500 kbps")
            })
    }));

    bob.ui.dispatch(UiAction::WatchStream {
        stream_id: sid2.clone(),
        password: None,
    });
    bob.send_pending();
    assert!(wait_until(WAIT_TIMEOUT, || {
        alice.push_video_frame(320, 240, [0x40, 0xd0, 0x60, 0xff]);
        std::thread::sleep(Duration::from_millis(35));
        alice.drain();
        bob.drain();
        bob.ui
            .vdo_streams
            .get(&sid2)
            .is_some_and(|info| info.state == VdoStreamStateDto::Active)
            && bob.services.vdo_frames.latest(&sid2).is_some()
    }));
    let decoded2 = bob
        .services
        .vdo_frames
        .latest(&sid2)
        .expect("decoded custom frame");
    assert_eq!((decoded2.width, decoded2.height), (320, 240));

    alice.shutdown();
    bob.shutdown();
    rt.block_on(server.shutdown());
}

#[test]
fn wayland_portal_reports_native_selector_and_opens_quality_picker() {
    let waker = Arc::new(emumble_core::NoopUiWaker);
    let cap = Arc::new(MockScreenCaptureHal::wayland_portal());
    let lb = Arc::new(MockLoopbackHal::new());
    let media = Arc::new(LiveMediaPipeline::with_hals(cap.clone(), lb));
    let services = LiveServices::in_memory_with_media_and_audio(
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(media),
        Some(Arc::new(emumble_audio::MockAudioHal::new())),
        Arc::new(NoopShortcutHost),
    )
    .expect("build wayland services");
    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services.clone()),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();
    handle
        .send_command(BackendCommand::RefreshCaptureSources)
        .expect("refresh sources");
    assert!(wait_until(WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.share_picker.has_native_display_selector
    }));
    assert!(!ui.share_picker.open);

    services.push_event(AppEvent::ServerSynced(emumble_core::MumbleServerSnapshot {
        own_session: 1,
        channels: vec![emumble_core::MumbleChannel {
            id: CHANNEL_ID,
            parent_id: Some(0),
            name: "Room".to_owned(),
            description_html: None,
            description_spans: Vec::new(),
            links: Vec::new(),
            temporary: false,
            position: 0,
            max_users: 0,
            is_enter_restricted: false,
            can_enter: true,
        }],
        users: vec![emumble_core::MumbleUser {
            session: 1,
            user_id: Some(1),
            name: "alice".to_owned(),
            channel_id: CHANNEL_ID,
            self_mute: false,
            self_deaf: false,
            mute: false,
            deaf: false,
            suppress: false,
            priority_speaker: false,
            recording: false,
            comment_html: None,
            comment_spans: Vec::new(),
            cert_hash: None,
        }],
        config: emumble_core::MumbleServerConfig::default(),
        permissions: Vec::new(),
    }));
    assert!(wait_until(WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.current_channel_id() == Some(CHANNEL_ID)
    }));

    assert!(ui.dispatch(UiAction::BeginScreenShare));
    assert!(ui.share_picker.open);
    assert!(
        !ui.take_pending_commands()
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::StartScreenShare(_)))
    );
    assert!(ui.dispatch(UiAction::SetSharePreset(VdoPreset::P1080_60)));
    assert!(ui.dispatch(UiAction::StartSharing));
    assert!(!ui.share_picker.open);
    let cmds = ui.take_pending_commands();
    assert!(cmds.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::StartScreenShare(dto)
            if dto.source_id == "wayland-portal"
                && dto.preset == VdoPreset::P1080_60
                && dto.no_password
    )));

    bridge.shutdown();
}
