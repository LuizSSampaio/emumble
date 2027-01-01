//! `emumble` binary entrypoint.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_shell;
mod shell_init;

use std::io::Write;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, OnceLock};

use emumble_app::logging::init_logging;
use emumble_app::services::{init_tls_provider, load_startup_config};
use emumble_app::state::AppState;
use emumble_app::tray::TrayController;
use emumble_core::AppPaths;
use rune::AppSpec;

use app_shell::{
    install_runtime, on_close_request_shell, on_focus_shell, on_key_capture_shell,
    on_key_up_capture_shell, on_modifiers_shell, on_popup_menu_shell, on_quit_shell,
    on_visibility_shell, poll_shell, setup_shell, shutdown_shell, view_shell,
};
use shell_init::{initial_ui_from_startup, install_tray};

pub(crate) fn shell_app_spec() -> AppSpec<AppState> {
    AppSpec {
        setup: Some(setup_shell),
        poll: Some(poll_shell),
        ..AppSpec::<AppState>::without_init("emumble", (1120.0, 720.0), view_shell)
    }
}

fn run_update_helper() -> Option<ExitCode> {
    let parsed = emumble_app::updater::parse_apply_update_args(std::env::args_os())?;
    let result = parsed
        .and_then(|args| emumble_app::updater::apply_update_from_file(&args.source, &args.target));
    Some(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(std::io::stderr(), "{err}");
            ExitCode::FAILURE
        }
    })
}

fn main() -> ExitCode {
    if let Some(code) = run_update_helper() {
        return code;
    }
    let paths_result = AppPaths::resolve();
    let _log_guard = init_logging(paths_result.as_ref().ok().map(|p| p.logs_dir.as_path()));

    rune::ensure_el_hooks();
    let startup = load_startup_config(paths_result);
    let mut initial_ui = initial_ui_from_startup(&startup);
    if let Some((level, message)) = init_tls_provider() {
        initial_ui.push_notification(level, message);
    }
    let initial_store = startup.store;
    let app_handle_slot = Arc::new(OnceLock::new());
    let slot_for_init = Arc::clone(&app_handle_slot);
    let tray_slot = Arc::new(Mutex::new(TrayController::new()));
    let tray_for_init = Arc::clone(&tray_slot);

    install_runtime(initial_store, tray_for_init, slot_for_init);
    let spec = shell_app_spec();

    let app = spec
        .with_init(move || initial_ui)
        .on_quit(on_quit_shell)
        .on_close_request(on_close_request_shell)
        .in_window_popup_menus(true)
        .on_popup_menu(on_popup_menu_shell)
        .allow_unmodified_shortcuts()
        .modifier_keys()
        .on_key_capture(on_key_capture_shell)
        .on_key_up_capture(on_key_up_capture_shell)
        .on_modifiers(on_modifiers_shell)
        .on_focus(on_focus_shell)
        .on_visibility(on_visibility_shell);
    let _ = app_handle_slot.set(app.handle());
    install_tray(&tray_slot, &app_handle_slot);

    let result = app.try_run();
    shutdown_shell();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!(error = %err, "application exited with error");
            let _ = writeln!(std::io::stderr(), "{err}");
            ExitCode::FAILURE
        }
    }
}
