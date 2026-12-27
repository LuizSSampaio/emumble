use std::sync::Arc;

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::{LiveServices, NoopShortcutHost, init_tls_provider};
use emumble_app::state::AppState;
use emumble_app::state::theme::template_theme;
use emumble_audio::MockAudioHal;
use emumble_core::config::{CustomTheme, ThemeAppearance};
use emumble_core::{AppPaths, BackendCommand, ConfigStore};
use emumble_mumble::LiveMumbleConfig;

use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, TempDirGuard, isolated_paths, wait_until};

#[test]
fn custom_theme_commands_persist_json_files_and_emit_updated_events() {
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

    let mut theme = template_theme("ocean", "Ocean", ThemeAppearance::Dark);
    theme.colors.bg = "#010203".to_owned();
    handle
        .send_command(BackendCommand::SaveCustomTheme(theme.clone()))
        .expect("save theme");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.custom_themes == vec![theme.clone()]
    }));
    let path = paths.themes_dir().join("ocean.json");
    let raw = std::fs::read_to_string(&path).expect("theme JSON written");
    assert_eq!(
        CustomTheme::from_json_str(&raw, &path).expect("valid theme json"),
        theme
    );
    let reopened = ConfigStore::open(paths.clone()).expect("reopen store");
    assert_eq!(reopened.custom_themes(), std::slice::from_ref(&theme));

    let mut updated = theme.clone();
    updated.name = "Ocean Updated".to_owned();
    updated.colors.bg = "#0a0b0c".to_owned();
    handle
        .send_command(BackendCommand::SaveCustomTheme(updated.clone()))
        .expect("update theme");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.custom_themes == vec![updated.clone()]
    }));
    let reopened = ConfigStore::open(paths.clone()).expect("reopen updated");
    assert_eq!(reopened.custom_themes(), std::slice::from_ref(&updated));

    handle
        .send_command(BackendCommand::DeleteCustomTheme {
            id: "ocean".to_owned(),
        })
        .expect("delete theme");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.custom_themes.is_empty()
    }));
    assert!(!path.exists(), "deleted theme JSON should be removed");
    let reopened = ConfigStore::open(paths).expect("reopen after delete");
    assert!(reopened.custom_themes().is_empty());
    bridge.shutdown();
}

#[test]
fn custom_theme_commands_work_in_memory_without_config_store() {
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

    let theme = template_theme("dusk", "Dusk", ThemeAppearance::Light);
    handle
        .send_command(BackendCommand::SaveCustomTheme(theme.clone()))
        .expect("save theme");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.custom_themes == vec![theme.clone()]
    }));
    handle
        .send_command(BackendCommand::DeleteCustomTheme {
            id: "dusk".to_owned(),
        })
        .expect("delete theme");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.custom_themes.is_empty()
    }));
    bridge.shutdown();
}
