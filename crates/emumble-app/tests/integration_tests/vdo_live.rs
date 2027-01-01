mod contracts;
mod fixtures;
mod gate2_probes;
mod password_watch_flow;

use std::sync::Arc;
use std::time::Duration;

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::init_tls_provider;
use emumble_app::state::{self, AppState};
use emumble_audio::AuxiliaryAudioTrack;
use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use emumble_core::events::{
    VdoChannelSwitchPolicy, VdoPublishStartDto, VdoSignalingStateDto, VdoStreamStateDto,
    VdoSubscribeArgsDto,
};
use emumble_core::{AppEvent, BackendCommand, NoticeLevel};
use emumble_media::LoopbackPcmSink;
use emumble_vdo::signal_server::SignalServer;
use emumble_vdo::{VdoCoordinator, VdoSignalingConfig, VdoSignalingState};

use self::fixtures::{BobPublisherHarness, alice_in_memory, make_announcement_msg, make_snapshot};
use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, wait_until};

#[test]
fn live_services_vdo_media_audio_lifecycle_and_shutdown() {
    let _ = init_tls_provider();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("build test tokio runtime");

    let (server, server_url) = rt.block_on(async {
        let srv = SignalServer::bind("127.0.0.1:0")
            .await
            .expect("bind signal server");
        let url = srv.url();
        (srv, url)
    });

    let waker = Arc::new(CountingWaker::default());
    let alice = alice_in_memory(waker.clone());
    let sig_cfg = VdoSignalingConfig {
        signaling_url: server_url,
        ice_servers: Vec::new(),
        connect_timeout_ms: 5_000,
    };
    alice
        .vdo_lifecycle
        .set_vdo_signaling_override(Some(sig_cfg.clone()));

    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(alice.clone()),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    handle
        .send_command(BackendCommand::StartScreenShare(VdoPublishStartDto {
            source_id: "display-0".to_owned(),
            label: "Invalid".to_owned(),
            channel_id: Some(10),
            preset: VdoPreset::P720_30,
            encoder: VdoEncoderPreference::Auto,
            codec: None,
            include_system_audio: false,
            password: Some("pw".to_owned()),
            no_password: true,
            include_password_in_invite: false,
            channel_switch_policy: VdoChannelSwitchPolicy::TearDown,
        }))
        .expect("send invalid start share");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.notifications
            .iter()
            .any(|(lvl, _)| *lvl == NoticeLevel::Error)
    }));

    let bob = BobPublisherHarness::new();
    let stream_id = "bob_live_share";
    rt.block_on(bob.start(sig_cfg.clone(), stream_id));

    alice.push_event(AppEvent::ServerSynced(make_snapshot(1, 10)));
    alice.push_event(AppEvent::TextMessageReceived(make_announcement_msg(
        2, 10, stream_id,
    )));
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.vdo_channel_streams
            .get(&10)
            .is_some_and(|list| list.iter().any(|s| s.stream_id == stream_id))
    }));

    handle
        .send_command(BackendCommand::SubscribeVdoStream(VdoSubscribeArgsDto {
            stream_id: stream_id.to_owned(),
            channel_id: Some(10),
            password: None,
            no_password: false,
            watch_gen: None,
        }))
        .expect("subscribe locked");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.vdo_password_prompt_stream.as_deref() == Some(stream_id)
    }));
    let _ = state::render(&ui);

    handle
        .send_command(BackendCommand::SubscribeVdoStream(VdoSubscribeArgsDto {
            stream_id: stream_id.to_owned(),
            channel_id: Some(10),
            password: Some("secret_pw".to_owned()),
            no_password: false,
            watch_gen: None,
        }))
        .expect("subscribe with password");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.vdo_signaling_state == VdoSignalingStateDto::Connected
            && ui
                .vdo_streams
                .get(stream_id)
                .is_some_and(|s| s.state == VdoStreamStateDto::Active)
    }));

    for i in 0..8u64 {
        let _ = bob.cap.push_solid_bgra_frame(
            "mock-monitor-0",
            320,
            240,
            [0x20, 0x80, 0xe0, 0xff],
            i * 33_333,
        );
        let _ = bob.lb.push_sine_wave(48_000, 2, 20, 440.0, 0.25);
        std::thread::sleep(Duration::from_millis(35));
    }
    bob.audio
        .on_loopback_pcm(&vec![0.15_f32; 960 * 2], 0, false);

    assert!(wait_until(Duration::from_secs(8), || {
        let _ = handle.drain_events(&mut ui);
        alice.vdo_frames.latest(stream_id).is_some()
            && ui.vdo_frames.get(stream_id).is_some_and(|f| f.seq >= 1)
            && alice.vdo_audio.aux_track(stream_id).is_some()
    }));

    let decoded = alice.vdo_frames.latest(stream_id).expect("decoded frame");
    assert_eq!(
        decoded.rgba8.len(),
        (decoded.width * decoded.height * 4) as usize
    );
    let track = alice.vdo_audio.aux_track(stream_id).expect("aux track");
    let mut out_pcm = vec![0.0_f32; 960];
    let _ = track.pull_48khz_stereo(&mut out_pcm);

    handle
        .send_command(BackendCommand::SetVdoStreamGainMillis {
            stream_id: stream_id.to_owned(),
            gain_millis: 1500,
        })
        .expect("set gain");
    handle
        .send_command(BackendCommand::SetVdoStreamMuted {
            stream_id: stream_id.to_owned(),
            muted: true,
        })
        .expect("set muted");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        (track.gain() - 1.5).abs() < 0.01
            && track.is_muted()
            && ui.vdo_channel_streams.get(&10).is_some_and(|list| {
                list.iter().any(|s| {
                    s.stream_id == stream_id && s.audio_gain_millis == 1500 && s.audio_muted
                })
            })
    }));
    let _ = state::render(&ui);

    handle
        .send_command(BackendCommand::UnsubscribeVdoStream {
            stream_id: stream_id.to_owned(),
        })
        .expect("unsubscribe");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        alice.vdo_frames.latest(stream_id).is_none()
            && alice.vdo_audio.aux_track(stream_id).is_none()
            && ui
                .vdo_streams
                .get(stream_id)
                .is_some_and(|s| s.state == VdoStreamStateDto::Stopped)
    }));

    alice.push_event(AppEvent::UserRemoved {
        session: 2,
        actor: None,
        reason: None,
        ban: false,
    });
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.vdo_channel_streams.is_empty()
    }));

    bridge.shutdown();
    assert_eq!(
        alice.live_vdo.signaling_state(),
        VdoSignalingState::Disconnected
    );
    assert!(alice.vdo_frames.stream_ids().is_empty());
    assert!(alice.vdo_audio.aux_track(stream_id).is_none());

    rt.block_on(async {
        bob.bridge.stop_outbound();
        bob.audio.stop_outbound(&bob.media);
        let _ = bob.vdo.disconnect().await;
        server.shutdown().await;
    });
}
