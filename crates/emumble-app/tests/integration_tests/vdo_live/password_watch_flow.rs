use std::sync::Arc;
use std::time::Duration;

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::init_tls_provider;
use emumble_app::state::{AppState, UiAction};
use emumble_core::{AppEvent, BackendCommand, VdoStreamStateDto};
use emumble_vdo::signal_server::SignalServer;
use emumble_vdo::{VdoCoordinator, VdoSignalingConfig};

use super::fixtures::{BobPublisherHarness, alice_in_memory, make_announcement_msg, make_snapshot};
use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, wait_until};

fn send_pending(ui: &mut AppState, handle: &emumble_app::bridge::BridgeHandle) {
    for cmd in ui.take_pending_commands() {
        handle.send_command(cmd).expect("send pending command");
    }
}

#[test]
fn ui_watch_locked_stream_prompts_for_password_and_decodes_frames() {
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
    let sig_cfg = VdoSignalingConfig {
        signaling_url: server_url,
        ice_servers: Vec::new(),
        connect_timeout_ms: 5_000,
    };
    let waker = Arc::new(CountingWaker::default());
    let alice = alice_in_memory(waker.clone());
    alice
        .vdo_lifecycle
        .set_vdo_signaling_override(Some(sig_cfg.clone()));
    let stream_id = "bob_locked_watch";
    let bob = BobPublisherHarness::new();
    rt.block_on(bob.start(sig_cfg, stream_id));

    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(alice.clone()),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();
    handle
        .send_command(BackendCommand::RefreshAudioDevices)
        .expect("start event forwarder");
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

    ui.dispatch(UiAction::WatchStream {
        stream_id: stream_id.to_owned(),
        password: None,
    });
    send_pending(&mut ui, &handle);
    assert!(
        wait_until(TEST_WAIT_TIMEOUT, || {
            let _ = handle.drain_events(&mut ui);
            ui.vdo_password_prompt_stream.as_deref() == Some(stream_id)
        }),
        "watching a locked stream must prompt for a password instead of stalling"
    );

    ui.dispatch(UiAction::SubmitStreamPassword {
        stream_id: stream_id.to_owned(),
        password: "secret_pw".to_owned(),
    });
    send_pending(&mut ui, &handle);
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.vdo_streams
            .get(stream_id)
            .is_some_and(|info| info.state == VdoStreamStateDto::Active)
    }));

    let got_frames = wait_until(Duration::from_secs(8), || {
        let _ = bob.cap.push_solid_bgra_frame(
            "mock-monitor-0",
            320,
            240,
            [0x20, 0x80, 0xe0, 0xff],
            bob.media.capture().status().published_frames * 33_333,
        );
        std::thread::sleep(Duration::from_millis(33));
        let _ = handle.drain_events(&mut ui);
        alice.vdo_frames.latest(stream_id).is_some()
            && ui.vdo_frames.get(stream_id).is_some_and(|f| f.seq >= 1)
    });
    bridge.shutdown();
    rt.block_on(async {
        bob.bridge.stop_outbound();
        bob.audio.stop_outbound(&bob.media);
        let _ = bob.vdo.disconnect().await;
        server.shutdown().await;
    });
    assert!(got_frames, "decoded video frames should reach the UI");
}
