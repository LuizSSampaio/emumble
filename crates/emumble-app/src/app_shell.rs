//! Application shell state, Rune view wiring, bridge polling, and tray integration.

use std::sync::{Arc, Mutex, OnceLock};

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, RuneWaker, UiBridge};
use emumble_app::services::{LiveServices, RuneShortcutHost, ShortcutHost};
use emumble_app::state::{self, AppState, VideoFramePresenter};
use emumble_app::tray::TrayController;
use emumble_core::{BackendCommand, ConfigStore, NoticeLevel, UiWaker};
use emumble_mumble::LiveMumbleConfig;
use rune::{AppHandle, CloseResponse, Cx, El, KeyEvent, Mods, Tx, Waker};

pub(crate) struct AppShell {
    pub(crate) ui: AppState,
    config_store: Option<Arc<Mutex<ConfigStore>>>,
    services: Option<LiveServices>,
    bridge: Option<UiBridge>,
    frames: VideoFramePresenter,
    tray: Arc<Mutex<TrayController>>,
    app_handle_slot: Arc<OnceLock<AppHandle<AppShell>>>,
}

impl AppShell {
    pub(crate) fn new(
        ui: AppState,
        config_store: Option<ConfigStore>,
        tray: Arc<Mutex<TrayController>>,
        app_handle_slot: Arc<OnceLock<AppHandle<AppShell>>>,
    ) -> Self {
        Self {
            ui,
            config_store: config_store.map(|store| Arc::new(Mutex::new(store))),
            services: None,
            bridge: None,
            frames: VideoFramePresenter::new(),
            tray,
            app_handle_slot,
        }
    }
}

pub(crate) fn setup_shell(shell: &mut AppShell, waker: Waker) {
    let ui_waker: Arc<dyn UiWaker> = Arc::new(RuneWaker(waker));
    let mumble_cfg = LiveMumbleConfig::default();
    let shortcut_host: Arc<dyn ShortcutHost> =
        Arc::new(RuneShortcutHost::new(Arc::clone(&shell.app_handle_slot)));

    let services_res = match &shell.config_store {
        Some(store) => {
            let guard = store.lock().unwrap_or_else(|e| e.into_inner());
            tracing::debug!(
                bookmarks = guard.bookmarks().len(),
                trusted_certs = guard.trusted_certs().len(),
                identities = guard.identities().len(),
                "AppShell attached to loaded ConfigStore"
            );
            drop(guard);
            LiveServices::from_config_store_with_audio(
                Arc::clone(store),
                Arc::clone(&ui_waker),
                mumble_cfg,
                None,
                shortcut_host,
            )
        }
        None => {
            tracing::debug!("AppShell running with default in-memory settings");
            LiveServices::in_memory_with_audio(
                Arc::clone(&ui_waker),
                mumble_cfg,
                None,
                shortcut_host,
            )
        }
    };

    let bridge_res = match services_res {
        Ok(services) => {
            services.log_summary();
            services.apply_startup_ptt();
            shell.services = Some(services.clone());
            UiBridge::start_with_handler(
                ui_waker,
                BridgeConfig::default(),
                LiveBackendHandler::with_services(services),
            )
        }
        Err(err) => {
            tracing::error!(error = %err, "failed to initialize live Mumble + Audio services");
            shell.ui.push_notification(
                NoticeLevel::Error,
                format!("Live services failed to initialize: {err}"),
            );
            UiBridge::start(ui_waker)
        }
    };

    match bridge_res {
        Ok(bridge) => {
            let _ = bridge
                .handle()
                .send_command(BackendCommand::RefreshAudioDevices);
            shell.bridge = Some(bridge);
        }
        Err(err) => {
            tracing::error!(error = %err, "failed to start async UI bridge");
            shell.services = None;
            shell.ui.push_notification(
                NoticeLevel::Error,
                format!("Backend failed to start: {err}"),
            );
        }
    }
}

fn execute_effect(shell: &mut AppShell, tx: &mut Tx, effect: state::UiEffect) -> bool {
    match effect {
        state::UiEffect::CopyText(text) => {
            tx.copy(text);
            false
        }
        state::UiEffect::OpenUrl(url) => {
            let _ = tx.open_url(&url);
            false
        }
        state::UiEffect::SetFullscreen(fullscreen) => {
            tx.set_full_screen(fullscreen);
            false
        }
        state::UiEffect::ShowWindow => {
            if let Some(handle) = shell.app_handle_slot.get() {
                handle.open();
            }
            false
        }
        state::UiEffect::HideWindow => {
            if let Some(handle) = shell.app_handle_slot.get() {
                handle.hide();
            }
            false
        }
        state::UiEffect::Quit => {
            if let Some(handle) = shell.app_handle_slot.get() {
                handle.quit();
            }
            false
        }
    }
}

fn maybe_write_identity_export(shell: &mut AppShell) -> bool {
    let Some(path) = shell.ui.pending_identity_export_path.clone() else {
        return false;
    };
    let Some((id, format, bytes)) = shell.ui.last_exported_identity.clone() else {
        return false;
    };
    shell.ui.pending_identity_export_path = None;
    match std::fs::write(&path, &bytes) {
        Ok(()) => {
            let message = format!(
                "Exported certificate {id} ({format:?}) to {}",
                path.display()
            );
            shell.ui.identity_manager.status_message = Some(message.clone());
            shell.ui.push_notification(NoticeLevel::Info, message);
        }
        Err(err) => {
            let message = format!("Failed to write exported certificate: {err}");
            shell.ui.identity_manager.status_message = Some(message.clone());
            shell.ui.push_notification(NoticeLevel::Error, message);
        }
    }
    true
}

pub(crate) fn poll_shell(shell: &mut AppShell, _t: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(bridge) = &shell.bridge {
        changed |= bridge.handle().drain_events(&mut shell.ui);
    }
    if let Some(services) = &shell.services {
        changed |= shell.frames.sync_from_store(&services.vdo_frames);
    }
    let effects = shell.ui.take_pending_effects();
    for effect in effects {
        changed |= execute_effect(shell, tx, effect);
    }
    let commands = shell.ui.take_pending_commands();
    if let Some(bridge) = &shell.bridge {
        for cmd in commands {
            let _ = bridge.handle().send_command(cmd);
            changed = true;
        }
    }
    changed |= maybe_write_identity_export(shell);
    if let Ok(mut tray) = shell.tray.lock() {
        changed |= tray.sync(&shell.ui);
    }
    changed
}

pub(crate) fn on_key_capture_shell(shell: &mut AppShell, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(services) = &shell.services
        && services.ptt.handle_key_down(ev, tx)
    {
        tx.live_only();
        return true;
    }
    false
}

pub(crate) fn on_key_up_capture_shell(shell: &mut AppShell, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(services) = &shell.services
        && services.ptt.handle_key_up(ev, tx)
    {
        tx.live_only();
        return true;
    }
    false
}

pub(crate) fn on_modifiers_shell(shell: &mut AppShell, mods: Mods, tx: &mut Tx) {
    if let Some(services) = &shell.services
        && services.ptt.handle_modifiers(mods)
    {
        tx.live_only();
    }
}

pub(crate) fn on_focus_shell(shell: &mut AppShell, focused: bool, tx: &mut Tx) {
    if let Some(services) = &shell.services
        && services.ptt.handle_focus_change(focused)
    {
        tx.live_only();
    }
}

pub(crate) fn on_close_request_shell(shell: &mut AppShell, _tx: &mut Tx) -> CloseResponse {
    let tray_installed = shell
        .tray
        .lock()
        .map(|tray| tray.is_installed())
        .unwrap_or(false);
    if shell.ui.settings.ui.minimize_to_tray_on_close && tray_installed {
        if let Some(handle) = shell.app_handle_slot.get() {
            handle.hide();
        }
        CloseResponse::Defer
    } else {
        CloseResponse::Close
    }
}

pub(crate) fn on_quit_shell(shell: &mut AppShell, _tx: &mut Tx) {
    if let Some(services) = &shell.services {
        services.ptt.shutdown();
    }
    if let Ok(mut tray) = shell.tray.lock() {
        tray.detach();
    }
    if let Some(mut bridge) = shell.bridge.take() {
        bridge.shutdown();
    }
    shell.services = None;
}

pub(crate) fn view_shell(shell: &AppShell, _cx: &mut Cx<AppShell>) -> El {
    state::render_with_frames(&shell.ui, Some(&shell.frames))
}
