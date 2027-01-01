//! Startup UI hydration and system tray installation helpers.

use std::sync::{Arc, Mutex, OnceLock};

use emumble_app::state::AppState;
use emumble_app::tray::{self, TrayController};
use emumble_core::{AppSettingsSnapshot, BackendCommand, ClientIdentitySummary};
use rune::{AppHandle, Tx};

pub(crate) fn startup_commands(auto_update: bool) -> Vec<BackendCommand> {
    let mut commands = vec![BackendCommand::RefreshAudioDevices];
    if auto_update {
        commands.push(BackendCommand::CheckForUpdates { auto_install: true });
    }
    commands
}

pub(crate) fn initial_ui_from_startup(startup: &emumble_app::services::StartupConfig) -> AppState {
    let mut ui = AppState::default();
    ui.share_picker.has_native_display_selector = emumble_media::current_platform_media_info()
        .display_server
        .has_native_display_selector();
    if let Some(store) = &startup.store {
        ui.bookmarks = store.bookmarks().to_vec();
        ui.color_schemes = store.color_schemes().to_vec();
        if let Ok(snapshot) = AppSettingsSnapshot::from_config(store.app_config()) {
            ui.settings = snapshot.clone();
            ui.settings_panel.draft = snapshot;
        }
        ui.client_identities = store
            .identities()
            .iter()
            .map(|meta| ClientIdentitySummary {
                id: meta.id.clone(),
                label: meta.label.clone(),
                common_name: meta.common_name.clone(),
                sha1_hex: meta.sha1_hex.clone(),
                sha256_hex: meta.sha256_hex.clone(),
                format: meta.format.into(),
                has_passphrase: meta.has_passphrase,
            })
            .collect();
    }
    for (level, message) in &startup.notices {
        ui.push_notification(*level, message.clone());
    }
    if !ui.settings.ui.setup_wizard_completed {
        ui.setup_wizard = emumble_app::state::SetupWizardState::opened_from(&ui.settings);
    }
    ui
}

pub(crate) fn install_tray(
    tray: &Arc<Mutex<TrayController>>,
    app_handle_slot: &Arc<OnceLock<AppHandle<AppState>>>,
) {
    let slot = Arc::clone(app_handle_slot);
    let res = tray.lock().map(|mut controller| {
        controller.install(move |event| {
            if let Some(action) = tray::action_for_tray_event(&event)
                && let Some(handle) = slot.get()
            {
                handle.update(move |ui: &mut AppState, _tx: &mut Tx| {
                    ui.dispatch(action.clone());
                });
            }
        })
    });
    match res {
        Ok(Ok(())) => tracing::debug!("system tray installed"),
        Ok(Err(err)) => tracing::debug!(error = %err, "system tray unavailable"),
        Err(_) => tracing::warn!("system tray controller lock poisoned"),
    }
}
