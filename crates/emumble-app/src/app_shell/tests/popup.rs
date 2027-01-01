use emumble_app::state::{AppState, SettingsTab, UiAction};
use emumble_core::config::{UiDensity, UiTheme, VdoEncoderPreference, VdoPreset};
use emumble_core::{AudioDeviceDirectionDto, BackendCommand};
use rune::{Key, KeyEvent};

use super::helpers::{
    click_key, click_settings_key, element_keys, open_settings, sample_device, shell_runtime,
};

#[test]
fn clicking_connect_bookmarks_button_dispatches_against_app_state() {
    let mut rt = shell_runtime(AppState::default());
    rt.frame(0.0);
    click_key(&mut rt, "connect-bookmarks-button");
    assert!(
        rt.state.bookmarks_open,
        "connect/bookmarks button should open the bookmarks modal"
    );
}

#[test]
fn settings_popup_has_centered_dialog_sidebar_search_and_working_filter() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    let keys = element_keys(&rt);
    for expected in [
        "settings-backdrop",
        "settings-dialog",
        "settings-sidebar",
        "settings-search-input",
        "settings-tab-voice-audio",
        "settings-tab-screen-share",
        "settings-tab-appearance",
        "settings-tab-notifications",
        "settings-tab-keybinds",
        "settings-tab-general",
        "settings-tab-updates",
        "settings-tab-advanced",
        "settings-nav-group-audio-video",
        "settings-nav-group-app",
        "settings-nav-group-system",
    ] {
        assert!(
            keys.contains(expected),
            "missing settings element {expected}"
        );
    }
    let dialog = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("settings-dialog"))
        .expect("settings dialog element");
    assert_eq!(dialog.role, "dialog");
    let [dx, dy, dw, dh] = dialog.rect;
    assert!(dw > 700.0 && dw <= 920.0, "dialog width {dw}");
    assert!(dh > 500.0 && dh <= 640.0, "dialog height {dh}");
    assert!(
        (dx + dw * 0.5 - 560.0).abs() < 4.0,
        "dialog centered x {dx}"
    );
    assert!(
        (dy + dh * 0.5 - 360.0).abs() < 4.0,
        "dialog centered y {dy}"
    );

    click_key(&mut rt, "settings-tab-appearance");
    assert_eq!(rt.state.settings_panel.tab, SettingsTab::Appearance);
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-appearance-section"));
    assert!(keys.contains("settings-ui-theme"));

    let search = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("settings-search-input"))
        .expect("search input");
    let [sx, sy, sw, sh] = search.rect;
    rt.pointer_down(sx + sw * 0.5, sy + sh * 0.5);
    rt.pointer_up(sx + sw * 0.5, sy + sh * 0.5);
    rt.frame(0.0);
    rt.key(KeyEvent::from(Key::Text("theme".into())));
    rt.frame(0.0);
    assert_eq!(rt.state.settings_panel.search.text(), "theme");
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-ui-theme"));
    assert!(!keys.contains("settings-vdo-quality-section"));
    assert!(keys.contains("settings-search-clear"));

    click_key(&mut rt, "settings-search-clear");
    assert!(rt.state.settings_panel.search.is_empty());
    rt.key(KeyEvent::from(Key::Text("no-such-setting".into())));
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-search-empty"));
    assert!(rt.state.dispatch(UiAction::ClearSettingsSearch));
}

#[test]
fn settings_controls_update_draft_and_save_theme_density_and_vdo_defaults() {
    let state = AppState {
        audio_inputs: vec![sample_device("mic-1", AudioDeviceDirectionDto::Input)],
        audio_outputs: vec![sample_device("spk-1", AudioDeviceDirectionDto::Output)],
        ..AppState::default()
    };
    let mut rt = shell_runtime(state);
    open_settings(&mut rt);

    click_settings_key(&mut rt, "settings-input-picker-toggle");
    click_settings_key(&mut rt, "settings-input-select-mic-1");
    assert_eq!(
        rt.state
            .settings_panel
            .draft
            .audio
            .input_device_id
            .as_deref(),
        Some("mic-1")
    );
    click_settings_key(&mut rt, "settings-input-picker-toggle");
    click_settings_key(&mut rt, "settings-input-default");
    assert_eq!(rt.state.settings_panel.draft.audio.input_device_id, None);
    click_settings_key(&mut rt, "settings-volume-up");
    assert_eq!(
        rt.state
            .settings_panel
            .draft
            .audio
            .master_output_gain_millis,
        1_050
    );
    click_settings_key(&mut rt, "settings-loopback-started");
    click_settings_key(&mut rt, "settings-loopback-stop");
    let commands = rt.state.take_pending_commands();
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, BackendCommand::StartAudioPreview))
    );
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, BackendCommand::StopAudioPreview))
    );

    click_settings_key(&mut rt, "settings-mode-vad");
    click_settings_key(&mut rt, "settings-toggle-aec");
    click_settings_key(&mut rt, "settings-vad-threshold-up");
    click_settings_key(&mut rt, "settings-vad-hold-up");
    click_settings_key(&mut rt, "settings-vad-attack-up");
    click_settings_key(&mut rt, "settings-opus-bitrate-64");
    click_settings_key(&mut rt, "settings-opus-frame-10");
    click_settings_key(&mut rt, "settings-opus-vbr-control");
    {
        let audio = &rt.state.settings_panel.draft.audio;
        assert_eq!(
            audio.transmission_mode,
            emumble_core::config::TransmissionMode::Vad
        );
        assert!(!audio.aec_enabled);
        assert_eq!(audio.vad_threshold_centi_db, -3700);
        assert_eq!(audio.vad_hold_ms, 300);
        assert_eq!(audio.vad_attack_ms, 30);
        assert_eq!(audio.opus_bitrate_bps, 64_000);
        assert_eq!(audio.opus_frame_ms, 10);
        assert!(!audio.opus_vbr);
    }

    click_key(&mut rt, "settings-tab-screen-share");
    let vdo_keys = element_keys(&rt);
    assert!(!vdo_keys.contains("settings-vdo-encoder-vaapi"));
    assert!(!vdo_keys.contains("settings-vdo-bitrate-up"));
    click_settings_key(&mut rt, "settings-vdo-auto-pause-preview-toggle");
    assert!(
        !rt.state
            .settings_panel
            .draft
            .vdo
            .auto_pause_preview_in_background
    );
    click_settings_key(&mut rt, "settings-vdo-show-advanced-toggle");
    assert!(rt.state.settings_panel.draft.ui.show_advanced_screen_share);
    click_settings_key(&mut rt, "settings-vdo-preset-1080p60");
    click_settings_key(&mut rt, "settings-vdo-encoder-vaapi");
    click_settings_key(&mut rt, "settings-vdo-bitrate-up");
    click_settings_key(&mut rt, "settings-vdo-system-audio-toggle");
    {
        let vdo = &rt.state.settings_panel.draft.vdo;
        assert_eq!(vdo.default_preset, VdoPreset::P1080_60);
        assert_eq!(vdo.preferred_encoder, VdoEncoderPreference::Vaapi);
        assert_eq!(vdo.custom_bitrate_kbps, Some(4_500));
        assert!(vdo.include_system_audio);
    }

    click_key(&mut rt, "settings-tab-appearance");
    click_settings_key(&mut rt, "settings-theme-light");
    click_settings_key(&mut rt, "settings-density-compact");
    click_key(&mut rt, "settings-tab-keybinds");
    click_settings_key(&mut rt, "settings-ui-mute-shortcut-bind");
    click_settings_key(&mut rt, "settings-ui-deafen-shortcut-bind");
    click_key(&mut rt, "settings-tab-general");
    click_settings_key(&mut rt, "settings-ui-minimize-tray-toggle");
    {
        let ui = &rt.state.settings_panel.draft.ui;
        assert_eq!(ui.theme, UiTheme::Light);
        assert_eq!(ui.density, UiDensity::Compact);
        assert_eq!(ui.mute_shortcut.as_deref(), Some("Ctrl+M"));
        assert_eq!(ui.deafen_shortcut.as_deref(), Some("Ctrl+D"));
        assert!(ui.minimize_to_tray_on_close);
    }

    click_key(&mut rt, "settings-save-button");
    assert_eq!(rt.state.settings, rt.state.settings_panel.draft);
    assert_eq!(rt.state.settings.ui.theme, UiTheme::Light);
    assert_eq!(rt.state.settings.ui.density, UiDensity::Compact);
    let commands = rt.state.take_pending_commands();
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, BackendCommand::ApplySettings(s) if s.ui.theme == UiTheme::Light))
    );
    rt.frame(1.0);
    let root = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("app root");
    assert_eq!(root.fill, rune::tok::theme(false).bg);
    click_key(&mut rt, "settings-close-button");
    assert!(!rt.state.settings_panel.open);

    click_key(&mut rt, "share-screen-button");
    assert_eq!(rt.state.share_picker.preset, VdoPreset::P1080_60);
    assert_eq!(rt.state.share_picker.encoder, VdoEncoderPreference::Vaapi);
    assert!(rt.state.share_picker.include_system_audio);
}

#[test]
fn certificates_open_from_settings_instead_of_top_bar() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    assert!(!element_keys(&rt).contains("client-certificates-button"));
    click_key(&mut rt, "settings-tab-advanced");
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-certificates-section"));
    assert!(keys.contains("settings-certificates-button"));
    click_settings_key(&mut rt, "settings-certificates-button");
    assert!(rt.state.identity_manager.open);
    assert!(element_keys(&rt).contains("identity-manager-modal"));
    click_key(&mut rt, "identity-manager-modal-close");
    assert!(!rt.state.identity_manager.open);
    assert!(rt.state.settings_panel.open);
    assert!(element_keys(&rt).contains("settings-dialog"));
}

#[test]
fn settings_popup_is_modal_and_escape_dismisses_it() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    let dialog = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("settings-dialog"))
        .expect("settings dialog");
    assert_eq!(dialog.role, "dialog");
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(0.016);
    assert!(!rt.state.settings_panel.open);
}
