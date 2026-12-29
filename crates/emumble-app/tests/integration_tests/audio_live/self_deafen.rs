use std::sync::{Arc, Mutex};

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::{LiveServices, NoopShortcutHost, init_tls_provider};
use emumble_app::state::{AppState, UiAction};
use emumble_audio::MockAudioHal;
use emumble_core::{BackendCommand, ConfigStore};
use emumble_mumble::LiveMumbleConfig;

use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, TempDirGuard, isolated_paths, wait_until};

#[test]
fn undeafen_restores_microphone_in_engine_and_voice_pipeline() {
    let _ = init_tls_provider();
    let temp = TempDirGuard::new("emumble-undeafen");
    let paths = isolated_paths(temp.path());
    let store = Arc::new(Mutex::new(ConfigStore::open(paths).expect("open store")));
    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::from_config_store_with_audio(
        Arc::clone(&store),
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(Arc::new(MockAudioHal::new())),
        Arc::new(NoopShortcutHost),
    )
    .expect("build LiveServices");

    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services.clone()),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    handle
        .send_command(BackendCommand::SetSelfDeaf(true))
        .expect("self deaf");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        let snap = services.audio.mixer_snapshot();
        snap.self_deafened
            && snap.self_muted
            && services.mumble.voice_pipeline().self_deaf()
            && services.mumble.voice_pipeline().self_mute()
    }));

    handle
        .send_command(BackendCommand::SetSelfDeaf(false))
        .expect("self undeaf");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        let snap = services.audio.mixer_snapshot();
        !snap.self_deafened
            && !snap.self_muted
            && !services.mumble.voice_pipeline().self_deaf()
            && !services.mumble.voice_pipeline().self_mute()
    }));

    bridge.shutdown();
}

#[test]
fn toggling_self_deaf_updates_mic_state_and_queues_command() {
    let mut ui = AppState::default();
    assert!(ui.dispatch(UiAction::SetSelfDeaf(true)));
    assert!(ui.self_deafened && ui.self_muted);
    assert!(
        ui.take_pending_commands()
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::SetSelfDeaf(true)))
    );

    assert!(ui.dispatch(UiAction::SetSelfDeaf(false)));
    assert!(!ui.self_deafened && !ui.self_muted);
    assert!(
        ui.take_pending_commands()
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::SetSelfDeaf(false)))
    );
}
