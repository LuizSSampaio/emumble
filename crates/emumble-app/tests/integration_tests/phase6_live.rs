use std::sync::{Arc, Mutex};

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::{LiveServices, NoopShortcutHost, init_tls_provider};
use emumble_app::state::AppState;
use emumble_audio::MockAudioHal;
use emumble_core::config::{ServerBookmark, UiDensity, UiTheme, VdoPreset};
use emumble_core::{AppPaths, AppSettingsSnapshot, BackendCommand, ConfigStore};
use emumble_mumble::LiveMumbleConfig;

use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, TempDirGuard, isolated_paths, wait_until};

#[test]
fn phase6_bookmark_and_settings_bridge_roundtrip() {
    let _ = init_tls_provider();
    let temp = TempDirGuard::new("emumble-phase6-bridge");
    let paths: AppPaths = isolated_paths(temp.path());
    let store = Arc::new(Mutex::new(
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

    let bookmark = ServerBookmark::new("Home", "voice.example.org", "alice").expect("bookmark");
    let bookmark_id = bookmark.id.clone();
    handle
        .send_command(BackendCommand::AddBookmark(bookmark.clone()))
        .expect("add bookmark");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.bookmarks.len() == 1
    }));
    assert_eq!(
        store.lock().unwrap().bookmarks()[0].label,
        "Home" // persisted
    );

    let mut edited = bookmark.clone();
    edited.label = "Home Renamed".to_owned();
    handle
        .send_command(BackendCommand::UpdateBookmark(edited))
        .expect("update bookmark");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.bookmarks[0].label == "Home Renamed"
    }));

    let second = ServerBookmark::new("Second", "voice2.example.org", "bob").expect("second");
    let second_id = second.id.clone();
    handle
        .send_command(BackendCommand::AddBookmark(second))
        .expect("add second");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.bookmarks.len() == 2
    }));
    handle
        .send_command(BackendCommand::ReorderBookmarks {
            ordered_ids: vec![second_id.clone(), bookmark_id.clone()],
        })
        .expect("reorder");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.bookmarks[0].id == second_id
    }));
    handle
        .send_command(BackendCommand::RemoveBookmark { id: second_id })
        .expect("remove");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.bookmarks.len() == 1
    }));
    assert_eq!(store.lock().unwrap().bookmarks().len(), 1);

    let mut settings = AppSettingsSnapshot::default();
    settings.audio.opus_bitrate_bps = 64_000;
    settings.vdo.default_preset = VdoPreset::P1080_60;
    settings.ui.theme = UiTheme::Light;
    settings.ui.density = UiDensity::Compact;
    handle
        .send_command(BackendCommand::ApplySettings(settings.clone()))
        .expect("apply settings");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.settings == settings
    }));
    let reopened = ConfigStore::open(paths).expect("reopen store");
    assert_eq!(reopened.app_config().ui.theme, UiTheme::Light);
    assert_eq!(
        reopened.app_config().vdo.default_preset,
        VdoPreset::P1080_60
    );
    assert_eq!(reopened.app_config().audio.opus_bitrate_bps, 64_000);

    ui.share_picker.loading = true;
    handle
        .send_command(BackendCommand::RefreshCaptureSources)
        .expect("refresh sources");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        !ui.share_picker.loading
    }));

    bridge.shutdown();
}
