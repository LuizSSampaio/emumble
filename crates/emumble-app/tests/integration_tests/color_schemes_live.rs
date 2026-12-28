use std::sync::Arc;

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::{LiveServices, NoopShortcutHost, init_tls_provider};
use emumble_app::state::AppState;
use emumble_app::state::theme::template_color_scheme;
use emumble_audio::MockAudioHal;
use emumble_core::config::ColorScheme;
use emumble_core::{AppPaths, BackendCommand, ConfigStore};
use emumble_mumble::LiveMumbleConfig;

use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, TempDirGuard, isolated_paths, wait_until};

#[test]
fn color_scheme_commands_persist_json_files_and_emit_updated_events() {
    let _ = init_tls_provider();
    let temp = TempDirGuard::new("emumble-themes-live");
    let paths: AppPaths = isolated_paths(temp.path());
    let store = Arc::new(std::sync::Mutex::new(
        ConfigStore::open(paths.clone()).expect("open store"),
    ));
    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::from_config_store_with_audio(
        Arc::clone(&store),
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(Arc::new(MockAudioHal::empty())),
        Arc::new(NoopShortcutHost),
    )
    .expect("live services");
    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services),
    )
    .expect("bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    let mut scheme = template_color_scheme("ocean", "Ocean");
    scheme.dark.colors.bg = "#010203".to_owned();
    scheme.light.colors.bg = "#fdfefe".to_owned();
    handle
        .send_command(BackendCommand::SaveColorScheme(Box::new(scheme.clone())))
        .expect("save scheme");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.color_schemes == vec![scheme.clone()]
    }));
    let path = paths.color_schemes_dir().join("ocean.json");
    let raw = std::fs::read_to_string(&path).expect("scheme JSON written");
    assert_eq!(
        ColorScheme::from_json_str(&raw, &path).expect("valid scheme json"),
        scheme
    );
    let reopened = ConfigStore::open(paths.clone()).expect("reopen store");
    assert_eq!(reopened.color_schemes(), std::slice::from_ref(&scheme));

    let mut updated = scheme.clone();
    updated.name = "Ocean Updated".to_owned();
    updated.dark.colors.bg = "#0a0b0c".to_owned();
    handle
        .send_command(BackendCommand::SaveColorScheme(Box::new(updated.clone())))
        .expect("update scheme");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.color_schemes == vec![updated.clone()]
    }));
    let reopened = ConfigStore::open(paths.clone()).expect("reopen updated");
    assert_eq!(reopened.color_schemes(), std::slice::from_ref(&updated));

    handle
        .send_command(BackendCommand::DeleteColorScheme {
            id: "ocean".to_owned(),
        })
        .expect("delete scheme");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.color_schemes.is_empty()
    }));
    assert!(!path.exists(), "deleted scheme JSON should be removed");
    let reopened = ConfigStore::open(paths).expect("reopen after delete");
    assert!(reopened.color_schemes().is_empty());
    bridge.shutdown();
}

#[test]
fn color_scheme_commands_work_in_memory_without_config_store() {
    let _ = init_tls_provider();
    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::in_memory_with_audio(
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(Arc::new(MockAudioHal::empty())),
        Arc::new(NoopShortcutHost),
    )
    .expect("in-memory services");
    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services),
    )
    .expect("bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    let scheme = template_color_scheme("dusk", "Dusk");
    handle
        .send_command(BackendCommand::SaveColorScheme(Box::new(scheme.clone())))
        .expect("save scheme");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.color_schemes == vec![scheme.clone()]
    }));
    handle
        .send_command(BackendCommand::DeleteColorScheme {
            id: "dusk".to_owned(),
        })
        .expect("delete scheme");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.color_schemes.is_empty()
    }));
    bridge.shutdown();
}
