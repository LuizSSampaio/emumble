use std::process::ExitCode;
use std::sync::{Arc, Mutex, OnceLock};

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, RuneWaker, UiBridge};
use emumble_app::logging::init_logging;
use emumble_app::services::{
    LiveServices, RuneShortcutHost, ShortcutHost, init_tls_provider, load_startup_config,
};
use emumble_app::state::{self, AppState};
use emumble_core::{AppPaths, BackendCommand, ConfigStore, NoticeLevel, UiWaker};
use emumble_mumble::LiveMumbleConfig;
use rune::{AppHandle, AppSpec, Cx, El, KeyEvent, Mods, Tx, Waker};

struct AppShell {
    ui: AppState,
    config_store: Option<Arc<Mutex<ConfigStore>>>,
    services: Option<LiveServices>,
    bridge: Option<UiBridge>,
    app_handle_slot: Arc<OnceLock<AppHandle<AppShell>>>,
}

impl AppShell {
    fn new(
        ui: AppState,
        config_store: Option<ConfigStore>,
        app_handle_slot: Arc<OnceLock<AppHandle<AppShell>>>,
    ) -> Self {
        Self {
            ui,
            config_store: config_store.map(|store| Arc::new(Mutex::new(store))),
            services: None,
            bridge: None,
            app_handle_slot,
        }
    }
}

fn setup_shell(shell: &mut AppShell, waker: Waker) {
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

fn poll_shell(shell: &mut AppShell, _t: f64, _tx: &mut Tx) -> bool {
    let Some(bridge) = &shell.bridge else {
        return false;
    };
    bridge.handle().drain_events(&mut shell.ui)
}

fn on_key_capture_shell(shell: &mut AppShell, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(services) = &shell.services
        && services.ptt.handle_key_down(ev, tx)
    {
        tx.live_only();
        return true;
    }
    false
}

fn on_key_up_capture_shell(shell: &mut AppShell, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(services) = &shell.services
        && services.ptt.handle_key_up(ev, tx)
    {
        tx.live_only();
        return true;
    }
    false
}

fn on_modifiers_shell(shell: &mut AppShell, mods: Mods, tx: &mut Tx) {
    if let Some(services) = &shell.services
        && services.ptt.handle_modifiers(mods)
    {
        tx.live_only();
    }
}

fn on_focus_shell(shell: &mut AppShell, focused: bool, tx: &mut Tx) {
    if let Some(services) = &shell.services
        && services.ptt.handle_focus_change(focused)
    {
        tx.live_only();
    }
}

fn on_quit_shell(shell: &mut AppShell, _tx: &mut Tx) {
    if let Some(services) = &shell.services {
        services.ptt.shutdown();
    }
    if let Some(mut bridge) = shell.bridge.take() {
        bridge.shutdown();
    }
    shell.services = None;
}

fn view_shell(shell: &AppShell, _cx: &mut Cx<AppShell>) -> El {
    state::render(&shell.ui)
}

fn main() -> ExitCode {
    let paths_result = AppPaths::resolve();
    let _log_guard = init_logging(paths_result.as_ref().ok().map(|p| p.logs_dir.as_path()));

    let startup = load_startup_config(paths_result);
    let mut initial_ui = AppState::default();
    for (level, message) in startup.notices {
        initial_ui.push_notification(level, message);
    }
    if let Some((level, message)) = init_tls_provider() {
        initial_ui.push_notification(level, message);
    }
    let initial_store = startup.store;
    let app_handle_slot = Arc::new(OnceLock::new());
    let slot_for_init = Arc::clone(&app_handle_slot);

    let spec = AppSpec {
        setup: Some(setup_shell),
        poll: Some(poll_shell),
        ..AppSpec::<AppShell>::without_init("emumble", (720.0, 520.0), view_shell)
    };

    let app = spec
        .with_init(move || AppShell::new(initial_ui, initial_store, slot_for_init))
        .on_quit(on_quit_shell)
        .allow_unmodified_shortcuts()
        .modifier_keys()
        .on_key_capture(on_key_capture_shell)
        .on_key_up_capture(on_key_up_capture_shell)
        .on_modifiers(on_modifiers_shell)
        .on_focus(on_focus_shell);
    let _ = app_handle_slot.set(app.handle());

    match app.try_run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!(error = %err, "application exited with error");
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
