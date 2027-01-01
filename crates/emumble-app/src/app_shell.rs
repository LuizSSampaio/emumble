//! Application shell runtime, Rune view wiring, bridge polling, and tray integration.

use std::cell::RefCell;
use std::sync::{Arc, Mutex, OnceLock};

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, RuneWaker, UiBridge};
use emumble_app::services::{LiveServices, RuneShortcutHost, ShortcutHost};
use emumble_app::state::{self, AppState, VideoFramePresenter};
use emumble_app::tray::TrayController;
use emumble_core::{ConfigStore, NoticeLevel, UiWaker};
use emumble_mumble::LiveMumbleConfig;
use rune::{AppHandle, Tx, Waker};

mod callbacks;
#[cfg(test)]
mod panels_tests;
#[cfg(test)]
mod tests;

pub(crate) use callbacks::{
    on_close_request_shell, on_focus_shell, on_key_capture_shell, on_key_up_capture_shell,
    on_modifiers_shell, on_popup_menu_shell, on_quit_shell, on_visibility_shell, shutdown_shell,
    view_shell,
};

struct ShellRuntime {
    config_store: Option<Arc<Mutex<ConfigStore>>>,
    services: Option<LiveServices>,
    bridge: Option<UiBridge>,
    frames: VideoFramePresenter,
    tray: Arc<Mutex<TrayController>>,
    app_handle_slot: Arc<OnceLock<AppHandle<AppState>>>,
    applied_scheme: Option<rune::ColorScheme>,
}

impl ShellRuntime {
    fn new(
        config_store: Option<ConfigStore>,
        tray: Arc<Mutex<TrayController>>,
        app_handle_slot: Arc<OnceLock<AppHandle<AppState>>>,
    ) -> Self {
        Self {
            config_store: config_store.map(|store| Arc::new(Mutex::new(store))),
            services: None,
            bridge: None,
            frames: VideoFramePresenter::new(),
            tray,
            app_handle_slot,
            applied_scheme: None,
        }
    }
}

impl ShellRuntime {
    fn shutdown(mut self) {
        if let Some(services) = &self.services {
            services.ptt.shutdown();
        }
        if let Ok(mut tray) = self.tray.lock() {
            tray.detach();
        }
        if let Some(mut bridge) = self.bridge.take() {
            bridge.shutdown();
        }
        self.services = None;
    }
}

struct ShellExitGuard;

impl Drop for ShellExitGuard {
    fn drop(&mut self) {
        if let Some(runtime) = take_runtime() {
            runtime.shutdown();
        }
    }
}

thread_local! {
    static SHELL_RUNTIME: RefCell<Option<ShellRuntime>> = const { RefCell::new(None) };
    static SHELL_EXIT_GUARD: RefCell<Option<ShellExitGuard>> = const { RefCell::new(None) };
}

pub(crate) fn install_runtime(
    config_store: Option<ConfigStore>,
    tray: Arc<Mutex<TrayController>>,
    app_handle_slot: Arc<OnceLock<AppHandle<AppState>>>,
) {
    let runtime = ShellRuntime::new(config_store, tray, app_handle_slot);
    SHELL_RUNTIME.with(|cell| *cell.borrow_mut() = Some(runtime));
}

fn with_runtime<R>(f: impl FnOnce(&mut ShellRuntime) -> R) -> Option<R> {
    SHELL_RUNTIME.with(|cell| cell.borrow_mut().as_mut().map(f))
}

fn with_runtime_ref<R>(f: impl FnOnce(&ShellRuntime) -> R) -> Option<R> {
    SHELL_RUNTIME.with(|cell| cell.borrow().as_ref().map(f))
}

fn take_runtime() -> Option<ShellRuntime> {
    SHELL_RUNTIME.with(|cell| cell.borrow_mut().take())
}

pub(crate) fn setup_shell(ui: &mut AppState, waker: Waker) {
    with_runtime(|runtime| initialize_shell(runtime, ui, waker));
    // Register after the tokio runtime used by UiBridge so this TLS destructor runs first.
    SHELL_EXIT_GUARD.with(|guard| {
        if guard.borrow().is_none() {
            *guard.borrow_mut() = Some(ShellExitGuard);
        }
    });
}

fn initialize_shell(runtime: &mut ShellRuntime, ui: &mut AppState, waker: Waker) {
    emumble_app::state::init_chat_images(waker.clone());
    let ui_waker: Arc<dyn UiWaker> = Arc::new(RuneWaker(waker));
    let mumble_cfg = LiveMumbleConfig::default();
    let shortcut_host: Arc<dyn ShortcutHost> =
        Arc::new(RuneShortcutHost::new(Arc::clone(&runtime.app_handle_slot)));

    let services_res = match &runtime.config_store {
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
            runtime.services = Some(services.clone());
            UiBridge::start_with_handler(
                ui_waker,
                BridgeConfig::default(),
                LiveBackendHandler::with_services(services),
            )
        }
        Err(err) => {
            tracing::error!(error = %err, "failed to initialize live Mumble + Audio services");
            ui.push_notification(
                NoticeLevel::Error,
                format!("Live services failed to initialize: {err}"),
            );
            UiBridge::start(ui_waker)
        }
    };

    match bridge_res {
        Ok(bridge) => {
            for cmd in crate::shell_init::startup_commands(ui.settings.ui.auto_update) {
                let _ = bridge.handle().send_command(cmd);
            }
            runtime.bridge = Some(bridge);
        }
        Err(err) => {
            tracing::error!(error = %err, "failed to start async UI bridge");
            runtime.services = None;
            ui.push_notification(
                NoticeLevel::Error,
                format!("Backend failed to start: {err}"),
            );
        }
    }
}

fn execute_effect(runtime: &ShellRuntime, tx: &mut Tx, effect: state::UiEffect) -> bool {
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
            if let Some(handle) = runtime.app_handle_slot.get() {
                handle.open();
            }
            false
        }
        state::UiEffect::HideWindow => {
            if let Some(handle) = runtime.app_handle_slot.get() {
                handle.hide();
            }
            false
        }
        state::UiEffect::Quit => {
            if let Some(handle) = runtime.app_handle_slot.get() {
                handle.quit();
            }
            false
        }
    }
}

fn maybe_write_identity_export(ui: &mut AppState) -> bool {
    let Some(path) = ui.pending_identity_export_path.clone() else {
        return false;
    };
    let Some((id, format, bytes)) = ui.last_exported_identity.clone() else {
        return false;
    };
    ui.pending_identity_export_path = None;
    match std::fs::write(&path, &bytes) {
        Ok(()) => {
            let message = format!(
                "Exported certificate {id} ({format:?}) to {}",
                path.display()
            );
            ui.identity_manager.status_message = Some(message.clone());
            ui.push_notification(NoticeLevel::Info, message);
        }
        Err(err) => {
            let message = format!("Failed to write exported certificate: {err}");
            ui.identity_manager.status_message = Some(message.clone());
            ui.push_notification(NoticeLevel::Error, message);
        }
    }
    true
}

pub(crate) fn poll_shell(ui: &mut AppState, _t: f64, tx: &mut Tx) -> bool {
    with_runtime(|runtime| poll_runtime(runtime, ui, tx)).unwrap_or(false)
}

fn poll_runtime(runtime: &mut ShellRuntime, ui: &mut AppState, tx: &mut Tx) -> bool {
    let mut changed = false;
    let scheme = state::theme::color_scheme_for_selection(&ui.settings.ui);
    if runtime.applied_scheme != Some(scheme) {
        tx.set_color_scheme(scheme);
        runtime.applied_scheme = Some(scheme);
        changed = true;
    }
    if let Some(bridge) = &runtime.bridge {
        changed |= bridge.handle().drain_events(ui);
    }
    if let Some(services) = &runtime.services {
        services
            .vdo_media
            .set_local_preview_paused(ui.is_local_preview_effectively_paused());
        changed |= runtime.frames.sync_from_store(&services.vdo_frames);
    }
    let effects = ui.take_pending_effects();
    for effect in effects {
        changed |= execute_effect(runtime, tx, effect);
    }
    let commands = ui.take_pending_commands();
    if let Some(bridge) = &runtime.bridge {
        for cmd in commands {
            let _ = bridge.handle().send_command(cmd);
            changed = true;
        }
    }
    changed |= maybe_write_identity_export(ui);
    if let Ok(mut tray) = runtime.tray.lock() {
        changed |= tray.sync(ui);
    }
    changed
}
