//! Settings persistence and application handlers for audio, VDO.ninja, and UI settings.

use std::sync::{Arc, Mutex};

use emumble_core::config::{AppConfig, UiSettings, VdoSettings};
use emumble_core::events::{AppEvent, AppSettingsSnapshot, NoticeLevel};
use emumble_core::{AudioSettingsUpdateDto, BackendCommand, EmumbleError};

use crate::services::LiveServices;

use super::audio_ops::handle_apply_audio_settings;
use super::fallback::FallbackState;
use super::waker::EventEmitter;

pub(super) fn try_handle_settings_command(
    services: &LiveServices,
    fallback: &Arc<Mutex<FallbackState>>,
    cmd: BackendCommand,
    events: &EventEmitter,
) -> Option<BackendCommand> {
    match cmd {
        BackendCommand::ApplySettings(snapshot) => {
            apply_settings(services, fallback, snapshot, events);
            None
        }
        BackendCommand::ApplyVdoSettings(vdo) => {
            let res = update_snapshot(services, fallback, |snapshot| {
                vdo.validate()?;
                snapshot.vdo = vdo;
                Ok(())
            });
            finish_snapshot(services, fallback, res, events);
            None
        }
        BackendCommand::ApplyUiSettings(ui) => {
            let res = update_snapshot(services, fallback, |snapshot| {
                ui.validate()?;
                snapshot.ui = ui;
                Ok(())
            });
            finish_snapshot(services, fallback, res, events);
            None
        }
        other => Some(other),
    }
}

fn apply_settings(
    services: &LiveServices,
    fallback: &Arc<Mutex<FallbackState>>,
    snapshot: AppSettingsSnapshot,
    events: &EventEmitter,
) {
    if let Err(err) = snapshot.validate() {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: format!("Invalid settings: {err}"),
        });
        return;
    }
    let audio = match snapshot.to_audio_settings() {
        Ok(audio) => audio,
        Err(err) => {
            events.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: err.to_string(),
            });
            return;
        }
    };
    let persist_res: Result<(), EmumbleError> = if let Some(store) = &services.config_store {
        let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .set_audio_settings(audio.clone())
            .and_then(|()| guard.set_vdo_settings(snapshot.vdo.clone()))
            .and_then(|()| guard.set_ui_settings(snapshot.ui.clone()))
            .and_then(|()| guard.save_config())
    } else {
        let mut guard = fallback.lock().unwrap_or_else(|e| e.into_inner());
        guard.settings.audio = audio.clone();
        guard.settings.vdo = snapshot.vdo.clone();
        guard.settings.ui = snapshot.ui.clone();
        Ok(())
    };
    if let Err(err) = persist_res {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: format!("Failed to save settings: {err}"),
        });
        return;
    }
    services
        .vdo_lifecycle
        .set_vdo_settings_override(if services.config_store.is_some() {
            None
        } else {
            Some(snapshot.vdo.clone())
        });
    handle_apply_audio_settings(services, snapshot.audio.clone(), events);
    events.emit(AppEvent::SettingsUpdated(snapshot));
}

fn update_snapshot(
    services: &LiveServices,
    fallback: &Arc<Mutex<FallbackState>>,
    mutate: impl FnOnce(&mut AppSettingsSnapshot) -> Result<(), EmumbleError>,
) -> Result<AppSettingsSnapshot, EmumbleError> {
    let mut snapshot = current_snapshot(services, fallback)?;
    mutate(&mut snapshot)?;
    snapshot.validate()?;
    let audio = snapshot.to_audio_settings()?;
    if let Some(store) = &services.config_store {
        let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .set_audio_settings(audio)
            .and_then(|()| guard.set_vdo_settings(snapshot.vdo.clone()))
            .and_then(|()| guard.set_ui_settings(snapshot.ui.clone()))
            .and_then(|()| guard.save_config())?;
    } else {
        let mut guard = fallback.lock().unwrap_or_else(|e| e.into_inner());
        guard.settings.vdo = snapshot.vdo.clone();
        guard.settings.ui = snapshot.ui.clone();
    }
    Ok(snapshot)
}

fn finish_snapshot(
    services: &LiveServices,
    _fallback: &Arc<Mutex<FallbackState>>,
    res: Result<AppSettingsSnapshot, EmumbleError>,
    events: &EventEmitter,
) {
    match res {
        Ok(snapshot) => {
            services
                .vdo_lifecycle
                .set_vdo_settings_override(if services.config_store.is_some() {
                    None
                } else {
                    Some(snapshot.vdo.clone())
                });
            events.emit(AppEvent::SettingsUpdated(snapshot));
        }
        Err(err) => {
            events.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: format!("Failed to save settings: {err}"),
            });
        }
    }
}

fn current_snapshot(
    services: &LiveServices,
    fallback: &Arc<Mutex<FallbackState>>,
) -> Result<AppSettingsSnapshot, EmumbleError> {
    if let Some(store) = &services.config_store {
        let guard = store.lock().unwrap_or_else(|e| e.into_inner());
        return AppSettingsSnapshot::from_config(guard.app_config());
    }
    let guard = fallback.lock().unwrap_or_else(|e| e.into_inner());
    let config = AppConfig {
        audio: services.current_audio_settings(),
        vdo: guard.settings.vdo.clone(),
        ui: guard.settings.ui.clone(),
        ..AppConfig::default()
    };
    Ok(AppSettingsSnapshot {
        audio: AudioSettingsUpdateDto::try_from(&config.audio)?,
        vdo: config.vdo,
        ui: config.ui,
    })
}

#[allow(dead_code)]
fn _bounds(_: UiSettings, _: VdoSettings) {}
