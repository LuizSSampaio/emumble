//! Headless UI tests for Sound Effects settings and per-sound toggles.

use emumble_app::state::{AppState, SettingsTab, UiAction};
use emumble_core::BackendCommand;
use rune::Runtime;

use super::helpers::{
    click_key, click_settings_key, element_keys, open_settings, scroll_settings, shell_runtime,
};

fn text_of(rt: &Runtime<AppState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .and_then(|el| el.text)
        .unwrap_or_default()
}

#[test]
fn sounds_page_offers_master_volume_and_every_individual_toggle() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    assert!(element_keys(&rt).contains("settings-tab-sounds"));
    click_key(&mut rt, "settings-tab-sounds");
    assert_eq!(rt.state.settings_panel.tab, SettingsTab::Sounds);
    assert_eq!(text_of(&rt, "settings-page-title"), "Sounds");

    scroll_settings(&mut rt, -4_000.0);
    let keys = element_keys(&rt);
    for expected in [
        "settings-sounds-section",
        "settings-ui-sounds-enabled",
        "settings-ui-sounds-enabled-toggle",
        "settings-ui-sounds-volume",
        "settings-sounds-volume-down",
        "settings-sounds-volume-up",
        "settings-ui-sound-connect-toggle",
        "settings-ui-sound-disconnect-toggle",
        "settings-ui-sound-mute-toggle",
        "settings-ui-sound-deafen-toggle",
        "settings-ui-sound-user-join-toggle",
        "settings-ui-sound-user-leave-toggle",
    ] {
        assert!(keys.contains(expected), "missing {expected}");
    }
    assert_eq!(text_of(&rt, "settings-sounds-volume-value"), "70%");
    assert!(rt.state.settings_panel.draft.sounds.enabled);
}

#[test]
fn toggles_and_volume_edit_the_draft_and_save_through_apply_settings() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    click_key(&mut rt, "settings-tab-sounds");
    scroll_settings(&mut rt, -4_000.0);

    click_settings_key(&mut rt, "settings-ui-sound-mute-toggle");
    assert!(!rt.state.settings_panel.draft.sounds.mute);
    assert!(rt.state.settings_panel.dirty);

    scroll_settings(&mut rt, -4_000.0);
    click_settings_key(&mut rt, "settings-ui-sound-user-leave-toggle");
    assert!(!rt.state.settings_panel.draft.sounds.user_leave);

    scroll_settings(&mut rt, 4_000.0);
    click_settings_key(&mut rt, "settings-sounds-volume-up");
    assert_eq!(rt.state.settings_panel.draft.sounds.volume_millis, 750);
    scroll_settings(&mut rt, 4_000.0);
    click_settings_key(&mut rt, "settings-sounds-volume-down");
    assert_eq!(rt.state.settings_panel.draft.sounds.volume_millis, 700);

    scroll_settings(&mut rt, 4_000.0);
    click_settings_key(&mut rt, "settings-ui-sounds-enabled-toggle");
    assert!(!rt.state.settings_panel.draft.sounds.enabled);

    click_key(&mut rt, "settings-save-button");
    assert!(!rt.state.settings.sounds.enabled);
    assert!(!rt.state.settings.sounds.mute);
    assert!(!rt.state.settings.sounds.user_leave);
    let commands = rt.state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::ApplySettings(snapshot)
            if !snapshot.sounds.enabled
                && !snapshot.sounds.mute
                && !snapshot.sounds.user_leave
                && snapshot.sounds.connect
    )));
}

#[test]
fn volume_and_master_switch_clamp_and_reset() {
    let mut state = AppState::default();
    assert!(state.dispatch(UiAction::OpenSettings));
    let mut draft = state.settings_panel.draft.clone();
    draft.sounds.volume_millis = 2_000;
    assert!(state.dispatch(UiAction::UpdateSettingsDraft(Box::new(draft))));
    assert!(state.dispatch(UiAction::ResetSettingsDraft));
    assert_eq!(state.settings_panel.draft.sounds.volume_millis, 700);

    let mut invalid = state.settings.clone();
    invalid.sounds.volume_millis = 2_500;
    assert!(invalid.validate().is_err());
    state.settings_panel.draft = invalid;
    assert!(!state.dispatch(UiAction::SaveSettings));
    assert!(state.settings_panel.save_error.is_some());
}
