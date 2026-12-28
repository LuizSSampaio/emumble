use emumble_app::state::{AppState, SettingsTab, UiAction};
use emumble_core::config::{UiDensity, UiTheme, VdoEncoderPreference, VdoPreset};
use emumble_core::{AudioDeviceDirectionDto, AudioDeviceDto, BackendCommand};

fn sample_device(id: &str, direction: AudioDeviceDirectionDto) -> AudioDeviceDto {
    AudioDeviceDto {
        id: id.to_owned(),
        name: format!("Device {id}"),
        direction,
        is_default: false,
        sample_rate_hz: 48_000,
        channels: 2,
    }
}

#[test]
fn settings_search_state_and_tab_selection_behave() {
    let mut state = AppState::default();
    assert!(state.dispatch(UiAction::OpenSettings));
    assert!(state.settings_panel.open);
    assert!(state.settings_panel.search.is_empty());
    assert!(
        state
            .take_pending_commands()
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::RefreshAudioDevices))
    );
    state.settings_panel.search.set("theme");
    assert!(!state.settings_panel.search.is_empty());
    assert!(state.dispatch(UiAction::ClearSettingsSearch));
    assert!(state.settings_panel.search.is_empty());
    assert!(!state.dispatch(UiAction::ClearSettingsSearch));
    state.settings_panel.search.set("vbr");
    assert!(state.dispatch(UiAction::SelectSettingsTab(SettingsTab::Appearance)));
    assert_eq!(state.settings_panel.tab, SettingsTab::Appearance);
    assert!(state.settings_panel.search.is_empty());
    assert!(!state.dispatch(UiAction::SelectSettingsTab(SettingsTab::Appearance)));
    state.settings_panel.search.set("x");
    assert!(state.dispatch(UiAction::SelectSettingsTab(SettingsTab::Appearance)));
    assert!(state.settings_panel.search.is_empty());
    // Reopening keeps the draft, clearing transient search.
    state.settings_panel.search.set("stale");
    assert!(state.dispatch(UiAction::CloseSettings));
    assert!(state.settings_panel.search.is_empty());
    assert!(state.dispatch(UiAction::OpenSettings));
}

#[test]
fn vdo_defaults_seed_share_picker_and_start_sharing_dto() {
    let mut state = AppState::default();
    state.settings.vdo.default_preset = VdoPreset::P1080_60;
    state.settings.vdo.preferred_encoder = VdoEncoderPreference::Vaapi;
    state.settings.vdo.include_system_audio = true;
    state.settings.vdo.custom_bitrate_kbps = Some(12_000);
    assert!(state.dispatch(UiAction::OpenSharePicker));
    assert_eq!(state.share_picker.preset, VdoPreset::P1080_60);
    assert_eq!(state.share_picker.encoder, VdoEncoderPreference::Vaapi);
    assert!(state.share_picker.include_system_audio);
    assert!(state.dispatch(UiAction::SelectShareSource("monitor-1".to_owned())));
    assert!(state.dispatch(UiAction::StartSharing));
    let commands = state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::StartScreenShare(dto)
            if dto.preset == VdoPreset::P1080_60
                && dto.encoder == VdoEncoderPreference::Vaapi
                && dto.include_system_audio
    )));
}

#[test]
fn audio_device_selection_and_master_volume_actions_update_draft() {
    let mut state = AppState {
        audio_inputs: vec![sample_device("mic-1", AudioDeviceDirectionDto::Input)],
        audio_outputs: vec![sample_device("spk-1", AudioDeviceDirectionDto::Output)],
        ..AppState::default()
    };
    assert!(state.dispatch(UiAction::OpenSettings));
    let mut draft = state.settings_panel.draft.clone();
    draft.audio.input_device_id = Some("mic-1".to_owned());
    draft.audio.output_device_id = Some("spk-1".to_owned());
    draft.audio.master_output_gain_millis = 1_200;
    assert!(state.dispatch(UiAction::UpdateSettingsDraft(Box::new(draft.clone()))));
    assert!(state.settings_panel.dirty);
    assert!(state.dispatch(UiAction::ResetSettingsDraft));
    assert!(!state.settings_panel.dirty);
    assert_eq!(state.settings_panel.draft, state.settings);
    // Saving all settings queues the full snapshot for backend application.
    let mut next = state.settings.clone();
    next.audio.vad_attack_ms = 40;
    next.audio.opus_vbr = false;
    next.vdo.default_preset = VdoPreset::Custom {
        bitrate_kbps: 6_000,
    };
    next.vdo.preferred_encoder = VdoEncoderPreference::Nvenc;
    next.ui.theme = UiTheme::Light;
    next.ui.density = UiDensity::Compact;
    next.ui.mute_shortcut = Some("Ctrl+M".to_owned());
    next.ui.deafen_shortcut = Some("Ctrl+D".to_owned());
    next.ui.minimize_to_tray_on_close = true;
    assert!(state.dispatch(UiAction::UpdateSettingsDraft(Box::new(next.clone()))));
    assert!(state.dispatch(UiAction::SaveSettings));
    assert_eq!(state.settings, next);
    let commands = state.take_pending_commands();
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::ApplySettings(snapshot) if *snapshot == next))
    );
    assert!(state.dispatch(UiAction::RefreshAudioDevices));
    assert!(
        state
            .take_pending_commands()
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::RefreshAudioDevices))
    );
}
