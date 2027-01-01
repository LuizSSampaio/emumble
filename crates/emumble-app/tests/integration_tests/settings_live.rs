use std::sync::{Arc, Mutex};

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::{LiveServices, NoopShortcutHost, init_tls_provider};
use emumble_app::state::AppState;
use emumble_audio::MockAudioHal;
use emumble_core::config::{
    SoundSettings, TransmissionMode, TurnServerConfig, UiDensity, UiSettings, UiTheme,
    VdoEncoderPreference, VdoPreset, VdoSettings,
};
use emumble_core::{
    AppPaths, AppSettingsSnapshot, AudioSettingsUpdateDto, BackendCommand, ConfigStore,
};
use emumble_mumble::LiveMumbleConfig;
use rune::{Key, KeyEvent, KeyPlatform, Mods};

use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, TempDirGuard, isolated_paths, wait_until};

fn full_settings() -> AppSettingsSnapshot {
    let audio = AudioSettingsUpdateDto {
        input_device_id: Some("mic-1".to_owned()),
        output_device_id: Some("spk-1".to_owned()),
        transmission_mode: TransmissionMode::PushToTalk,
        ptt_shortcut: Some("Ctrl+Shift+T".to_owned()),
        ptt_release_delay_ms: 220,
        vad_threshold_centi_db: -3200,
        vad_attack_ms: 40,
        vad_hold_ms: 320,
        aec_enabled: false,
        noise_suppression_enabled: false,
        agc_enabled: false,
        master_output_gain_millis: 1_250,
        opus_bitrate_bps: 64_000,
        opus_frame_ms: 10,
        opus_vbr: false,
    };
    let vdo = VdoSettings {
        signaling_url: "wss://signal.example.org/ws".to_owned(),
        preferred_encoder: VdoEncoderPreference::MediaFoundation,
        include_system_audio: true,
        auto_pause_preview_in_background: false,
        custom_bitrate_kbps: Some(12_000),
        stun_servers: vec!["stun:stun.example.org:3478".to_owned()],
        default_preset: VdoPreset::Custom {
            bitrate_kbps: 6_000,
        },
        turn_servers: vec![
            TurnServerConfig::new(
                "turns:turn.example.org:5349",
                Some("relay-user".to_owned()),
                Some("relay-secret".to_owned()),
            )
            .expect("turn server"),
        ],
    };
    let ui = UiSettings {
        theme: UiTheme::Light,
        color_scheme: None,
        density: UiDensity::Compact,
        mute_shortcut: Some("Ctrl+M".to_owned()),
        deafen_shortcut: Some("Ctrl+D".to_owned()),
        minimize_to_tray_on_close: true,
        auto_update: true,
        notifications_enabled: true,
        toast_notifications: true,
        show_mumble_session_summary: true,
        show_audio_voice_panel: true,
        show_vdo_debug_panel: true,
        show_advanced_screen_share: true,
        setup_wizard_completed: true,
    };
    let sounds = SoundSettings {
        enabled: true,
        volume_millis: 1_100,
        connect: true,
        disconnect: false,
        mute: true,
        deafen: false,
        user_join: true,
        user_leave: false,
    };
    AppSettingsSnapshot {
        audio,
        vdo,
        ui,
        sounds,
    }
}

#[test]
fn settings_apply_persist_and_reach_live_services_and_individual_commands_work() {
    let _ = init_tls_provider();
    let temp = TempDirGuard::new("emumble-settings-live");
    let paths: AppPaths = isolated_paths(temp.path());
    let store = Arc::new(Mutex::new(
        ConfigStore::open(paths.clone()).expect("open store"),
    ));
    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::from_config_store_with_audio(
        Arc::clone(&store),
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(Arc::new(MockAudioHal::new())),
        Arc::new(NoopShortcutHost),
    )
    .expect("live services");
    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services.clone()),
    )
    .expect("bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    let settings = full_settings();
    handle
        .send_command(BackendCommand::ApplySettings(settings.clone()))
        .expect("apply settings");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.settings == settings
    }));

    let expected_audio = settings.to_audio_settings().expect("valid audio");
    assert_eq!(services.current_audio_settings(), expected_audio);
    assert_eq!(services.vdo_lifecycle.current_vdo_settings(), settings.vdo);
    let gain = services.audio.mixer_snapshot().master_gain;
    assert!((gain - 1.25).abs() < 0.001, "master gain {gain}");

    // Applied PTT shortcut is active for the in-window fallback path.
    let ptt_key = KeyEvent {
        key: Key::Text("t".to_owned()),
        mods: Mods {
            ctrl: true,
            shift: true,
            cmd: !cfg!(target_os = "macos"),
            ..Mods::NONE
        },
    };
    assert!(services.ptt.handle_key_event_down(
        &ptt_key,
        Some('t'),
        None,
        None,
        KeyPlatform::Linux,
        false
    ));

    let reopened = ConfigStore::open(paths.clone()).expect("reopen store");
    let config = reopened.app_config();
    assert_eq!(config.audio.transmission_mode, TransmissionMode::PushToTalk);
    assert_eq!(config.audio.ptt_shortcut.as_deref(), Some("Ctrl+Shift+T"));
    assert_eq!(config.audio.vad_attack_ms, 40);
    assert_eq!(config.audio.opus_bitrate_bps, 64_000);
    assert_eq!(config.audio.opus_frame_ms, 10);
    assert!(!config.audio.opus_vbr);
    assert!(!config.audio.aec_enabled);
    assert_eq!(config.vdo, settings.vdo);
    assert_eq!(config.ui, settings.ui);
    assert_eq!(config.sounds, settings.sounds);
    assert_eq!(services.sound_effects.settings(), settings.sounds);
    assert!(!format!("{:?}", config.vdo).contains("relay-secret"));

    let mut next_vdo = settings.vdo.clone();
    next_vdo.signaling_url = "wss://second.example.org/ws".to_owned();
    next_vdo.preferred_encoder = VdoEncoderPreference::Software;
    next_vdo.include_system_audio = false;
    handle
        .send_command(BackendCommand::ApplyVdoSettings(next_vdo.clone()))
        .expect("apply vdo");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.settings.vdo == next_vdo
    }));
    assert_eq!(services.vdo_lifecycle.current_vdo_settings(), next_vdo);

    let mut next_ui = settings.ui.clone();
    next_ui.theme = UiTheme::System;
    next_ui.density = UiDensity::Standard;
    next_ui.mute_shortcut = None;
    next_ui.deafen_shortcut = None;
    next_ui.minimize_to_tray_on_close = false;
    next_ui.auto_update = false;
    handle
        .send_command(BackendCommand::ApplyUiSettings(next_ui.clone()))
        .expect("apply ui");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.settings.ui == next_ui
    }));

    let reopened = ConfigStore::open(paths).expect("reopen after partial applies");
    assert_eq!(reopened.app_config().vdo, next_vdo);
    assert_eq!(reopened.app_config().ui, next_ui);
    bridge.shutdown();
}
