//! Asynchronous GitHub release update checks and installation commands.

use std::sync::Arc;

use emumble_core::{AppEvent, BackendCommand, NoticeLevel, UpdatePhaseDto, UpdateStatusDto};

use crate::services::LiveServices;
use crate::updater::{UpdateCheck, UpdateService};

use super::waker::EventEmitter;

struct BusyGuard(Arc<UpdateService>);

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.release();
    }
}

pub(super) fn try_handle_update_command(
    services: &LiveServices,
    cmd: BackendCommand,
    events: &EventEmitter,
) -> Option<BackendCommand> {
    match cmd {
        BackendCommand::CheckForUpdates { auto_install } => {
            spawn_update(services, auto_install, events);
            None
        }
        BackendCommand::InstallUpdate => {
            spawn_update(services, true, events);
            None
        }
        other => Some(other),
    }
}

fn spawn_update(services: &LiveServices, auto_install: bool, events: &EventEmitter) {
    let updater = Arc::clone(&services.updater);
    if !updater.try_acquire() {
        return;
    }
    let guard_owner = Arc::clone(&updater);
    let events = events.clone();
    events.emit(AppEvent::UpdateStatusChanged(UpdateStatusDto::checking()));
    tokio::spawn(async move {
        let _busy = BusyGuard(guard_owner);
        run_update(&updater, auto_install, &events).await;
    });
}

async fn run_update(updater: &UpdateService, auto_install: bool, events: &EventEmitter) {
    let check = match updater.check().await {
        Ok(check) => check,
        Err(err) => {
            emit_failed(events, err.to_string());
            return;
        }
    };
    if !check.update_available {
        events.emit(AppEvent::UpdateStatusChanged(status_from_check(
            &check,
            UpdatePhaseDto::UpToDate,
            format!("emumble {} is up to date.", check.current_version),
        )));
        return;
    }
    if !auto_install {
        events.emit(AppEvent::UpdateStatusChanged(status_from_check(
            &check,
            UpdatePhaseDto::Available,
            format!("emumble {} is available.", check.latest_version),
        )));
        return;
    }
    events.emit(AppEvent::UpdateStatusChanged(status_from_check(
        &check,
        UpdatePhaseDto::Downloading,
        format!("Downloading emumble {}...", check.latest_version),
    )));
    match updater.install(&check).await {
        Ok(version) => {
            let status = status_from_check(
                &check,
                UpdatePhaseDto::Installed,
                format!(
                    "Updated to emumble {version}. Restart emumble to finish applying the update."
                ),
            );
            let message = status.message.clone().unwrap_or_default();
            events.emit(AppEvent::UpdateStatusChanged(status));
            events.emit(AppEvent::Notification {
                level: NoticeLevel::Info,
                message,
            });
        }
        Err(err) => {
            emit_failed_with_check(events, &check, err.to_string());
        }
    }
}

fn status_from_check(
    check: &UpdateCheck,
    phase: UpdatePhaseDto,
    message: String,
) -> UpdateStatusDto {
    UpdateStatusDto {
        phase,
        current_version: check.current_version.clone(),
        latest_version: Some(check.latest_version.clone()),
        release_url: check.release_url.clone(),
        asset_name: check.asset.as_ref().map(|asset| asset.name.clone()),
        message: Some(message),
    }
}

fn emit_failed(events: &EventEmitter, message: String) {
    emit_failed_with_check(
        events,
        &UpdateCheck {
            current_version: emumble_core::APP_VERSION.to_owned(),
            latest_version: String::new(),
            update_available: false,
            release_url: None,
            asset: None,
        },
        message,
    );
}

fn emit_failed_with_check(events: &EventEmitter, check: &UpdateCheck, message: String) {
    let status = UpdateStatusDto {
        phase: UpdatePhaseDto::Failed,
        current_version: check.current_version.clone(),
        latest_version: (!check.latest_version.is_empty()).then(|| check.latest_version.clone()),
        release_url: check.release_url.clone(),
        asset_name: check.asset.as_ref().map(|asset| asset.name.clone()),
        message: Some(message.clone()),
    };
    events.emit(AppEvent::UpdateStatusChanged(status));
    events.emit(AppEvent::Notification {
        level: NoticeLevel::Error,
        message: format!("Update failed: {message}"),
    });
}
