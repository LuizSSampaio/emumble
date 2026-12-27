use emumble_app::state::{AppState, SettingsTab};
use emumble_core::{AppEvent, BackendCommand, UpdatePhaseDto, UpdateStatusDto};

use super::helpers::{click_key, element_keys, open_settings, shell_runtime};

fn available_status() -> UpdateStatusDto {
    UpdateStatusDto {
        phase: UpdatePhaseDto::Available,
        current_version: "0.1.0".to_owned(),
        latest_version: Some("0.2.0".to_owned()),
        release_url: Some("https://github.com/LuizSSampaio/emumble/releases/tag/v0.2.0".to_owned()),
        asset_name: Some("emumble-linux-x64".to_owned()),
        message: Some("emumble 0.2.0 is available.".to_owned()),
    }
}

#[test]
fn updates_tab_has_opt_in_toggle_and_manual_check_button() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-tab-updates"));

    click_key(&mut rt, "settings-tab-updates");
    assert_eq!(rt.state.settings_panel.tab, SettingsTab::Updates);
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-updates-auto-section"));
    assert!(keys.contains("settings-updates-manual-section"));
    assert!(keys.contains("settings-updates-auto-toggle"));
    assert!(keys.contains("settings-updates-check-button"));
    assert!(keys.contains("settings-updates-status"));
    assert!(!keys.contains("settings-updates-install-button"));
    assert!(!rt.state.settings_panel.draft.ui.auto_update);
}

#[test]
fn manual_check_queues_check_and_available_update_shows_install_button() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    click_key(&mut rt, "settings-tab-updates");
    click_key(&mut rt, "settings-updates-check-button");
    assert_eq!(rt.state.update_status.phase, UpdatePhaseDto::Checking);
    let commands = rt.state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::CheckForUpdates {
            auto_install: false
        }
    )));

    assert!(
        rt.state
            .apply_event(AppEvent::UpdateStatusChanged(available_status()))
    );
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(
        keys.contains("settings-updates-install-button"),
        "keys={keys:?}"
    );
    assert!(keys.contains("settings-updates-status"));

    click_key(&mut rt, "settings-updates-install-button");
    assert_eq!(rt.state.update_status.phase, UpdatePhaseDto::Downloading);
    let commands = rt.state.take_pending_commands();
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::InstallUpdate))
    );
}

#[test]
fn enabling_auto_update_drafts_persists_and_starts_auto_check() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    click_key(&mut rt, "settings-tab-updates");
    click_key(&mut rt, "settings-updates-auto-toggle");
    assert!(rt.state.settings_panel.draft.ui.auto_update);
    assert!(rt.state.settings_panel.dirty);
    let _ = rt.state.take_pending_commands();

    click_key(&mut rt, "settings-save-button");
    assert!(rt.state.settings.ui.auto_update);
    let commands = rt.state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::ApplySettings(snapshot) if snapshot.ui.auto_update
    )));
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::CheckForUpdates { auto_install: true }))
    );
}

#[test]
fn startup_commands_include_auto_update_only_when_opt_in_enabled() {
    let disabled = crate::shell_init::startup_commands(false);
    assert!(matches!(
        disabled.as_slice(),
        [BackendCommand::RefreshAudioDevices]
    ));
    let enabled = crate::shell_init::startup_commands(true);
    assert!(
        enabled
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::RefreshAudioDevices))
    );
    assert!(
        enabled
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::CheckForUpdates { auto_install: true }))
    );
}
