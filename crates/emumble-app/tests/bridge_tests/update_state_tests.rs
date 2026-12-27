use emumble_app::state::{AppState, UiAction};
use emumble_core::config::UiSettings;
use emumble_core::{AppEvent, BackendCommand, UpdatePhaseDto, UpdateStatusDto};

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
fn default_update_state_is_idle_and_opt_in_setting_defaults_off() {
    let state = AppState::default();
    assert_eq!(state.update_status.phase, UpdatePhaseDto::Idle);
    assert_eq!(
        state.update_status.current_version,
        emumble_core::APP_VERSION
    );
    assert!(state.update_status.latest_version.is_none());
    assert!(!UiSettings::default().auto_update);
}

#[test]
fn check_and_install_actions_queue_commands_for_manual_updates() {
    let mut state = AppState::default();
    assert!(state.dispatch(UiAction::CheckForUpdates));
    assert_eq!(state.update_status.phase, UpdatePhaseDto::Checking);
    let commands = state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::CheckForUpdates {
            auto_install: false
        }
    )));

    // Install is ignored until a newer version is available.
    assert!(!state.dispatch(UiAction::InstallUpdate));
    assert!(state.take_pending_commands().is_empty());

    assert!(state.apply_event(AppEvent::UpdateStatusChanged(available_status())));
    assert_eq!(state.update_status.phase, UpdatePhaseDto::Available);
    assert_eq!(state.update_status.latest_version.as_deref(), Some("0.2.0"));
    assert!(!state.apply_event(AppEvent::UpdateStatusChanged(available_status())));

    assert!(state.dispatch(UiAction::InstallUpdate));
    assert_eq!(state.update_status.phase, UpdatePhaseDto::Downloading);
    let commands = state.take_pending_commands();
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::InstallUpdate))
    );
}

#[test]
fn saving_auto_update_enabled_queues_automatic_install_check_once() {
    let mut state = AppState::default();
    let mut snapshot = state.settings.clone();
    snapshot.ui.auto_update = true;
    assert!(state.dispatch(UiAction::UpdateSettingsDraft(Box::new(snapshot))));
    assert!(state.dispatch(UiAction::SaveSettings));
    let commands = state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::ApplySettings(s) if s.ui.auto_update
    )));
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::CheckForUpdates { auto_install: true }))
    );
    assert_eq!(state.update_status.phase, UpdatePhaseDto::Checking);

    // Saving again while auto_update is already enabled must not re-trigger it.
    state.apply_event(AppEvent::UpdateStatusChanged(UpdateStatusDto {
        phase: UpdatePhaseDto::UpToDate,
        current_version: "0.1.0".to_owned(),
        latest_version: Some("0.1.0".to_owned()),
        release_url: None,
        asset_name: None,
        message: Some("up to date".to_owned()),
    }));
    let mut other = state.settings.clone();
    other.ui.theme = emumble_core::config::UiTheme::Light;
    assert!(state.dispatch(UiAction::UpdateSettingsDraft(Box::new(other))));
    assert!(state.dispatch(UiAction::SaveSettings));
    let commands = state.take_pending_commands();
    assert!(
        !commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::CheckForUpdates { .. }))
    );

    // Disabling auto update should not trigger a check either.
    let mut disabled = state.settings.clone();
    disabled.ui.auto_update = false;
    assert!(state.dispatch(UiAction::UpdateSettingsDraft(Box::new(disabled))));
    assert!(state.dispatch(UiAction::SaveSettings));
    let commands = state.take_pending_commands();
    assert!(
        !commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::CheckForUpdates { .. }))
    );
}

#[test]
fn update_status_event_rejects_noop_updates() {
    let mut state = AppState::default();
    let checking = UpdateStatusDto::checking();
    assert!(state.apply_event(AppEvent::UpdateStatusChanged(checking.clone())));
    assert!(!state.apply_event(AppEvent::UpdateStatusChanged(checking)));
    let failed = UpdateStatusDto::failed("offline");
    assert!(state.apply_event(AppEvent::UpdateStatusChanged(failed)));
    assert_eq!(state.update_status.phase, UpdatePhaseDto::Failed);
    assert_eq!(state.update_status.message.as_deref(), Some("offline"));
    // Rendering must remain panic-free for every update phase.
    for phase in [
        UpdatePhaseDto::Idle,
        UpdatePhaseDto::Checking,
        UpdatePhaseDto::UpToDate,
        UpdatePhaseDto::Available,
        UpdatePhaseDto::Downloading,
        UpdatePhaseDto::Installed,
        UpdatePhaseDto::Failed,
    ] {
        state.update_status.phase = phase;
        state.settings_panel.open = true;
        state.settings_panel.tab = emumble_app::state::SettingsTab::Updates;
        let _ = emumble_app::state::render(&state);
    }
}
