//! Rune lifecycle and input callbacks operating on the shell's `AppState`.

use emumble_app::state::{self, AppState};
use rune::{CloseResponse, Cx, El, KeyEvent, Mods, Tx};

use super::{take_runtime, with_runtime, with_runtime_ref};

pub(crate) fn on_key_capture_shell(ui: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ui.setup_wizard.open && ui.setup_wizard.ptt_capture_active {
        if matches!(ev.key, rune::Key::Modifier { .. }) {
            return true;
        }
        if matches!(ev.key, rune::Key::Escape) && ev.mods.is_empty() {
            ui.dispatch(emumble_app::state::UiAction::ToggleSetupWizardPttCapture);
            return true;
        }
        if let Some(shortcut) = state::shortcuts::shortcut_from_key_event(ev) {
            ui.dispatch(emumble_app::state::UiAction::CompleteSetupWizardPttCapture(
                shortcut,
            ));
        }
        tx.live_only();
        return true;
    }
    if ui.settings_panel.ptt_capture_active {
        if matches!(ev.key, rune::Key::Modifier { .. }) {
            return true;
        }
        if matches!(ev.key, rune::Key::Escape) && ev.mods.is_empty() {
            ui.dispatch(emumble_app::state::UiAction::TogglePttCapture);
            return true;
        }
        if let Some(shortcut) = state::shortcuts::shortcut_from_key_event(ev) {
            ui.dispatch(emumble_app::state::UiAction::CompletePttCapture(shortcut));
        }
        tx.live_only();
        return true;
    }
    if with_runtime(|runtime| {
        if let Some(services) = &runtime.services
            && services.ptt.handle_key_down(ev, tx)
        {
            tx.live_only();
            return true;
        }
        false
    })
    .unwrap_or(false)
    {
        return true;
    }
    if let Some(action) = state::shortcuts::ui_shortcut_action(
        &ui.settings.ui,
        ev,
        tx.key_base(),
        tx.physical_key(),
        Some(tx.key_modifier_state()),
        tx.key_platform(),
    ) {
        ui.dispatch(action);
        tx.live_only();
        return true;
    }
    false
}

pub(crate) fn on_key_up_capture_shell(_ui: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    with_runtime(|runtime| {
        if let Some(services) = &runtime.services
            && services.ptt.handle_key_up(ev, tx)
        {
            tx.live_only();
            return true;
        }
        false
    })
    .unwrap_or(false)
}

pub(crate) fn on_modifiers_shell(_ui: &mut AppState, mods: Mods, tx: &mut Tx) {
    let _ = with_runtime(|runtime| {
        if let Some(services) = &runtime.services
            && services.ptt.handle_modifiers(mods)
        {
            tx.live_only();
        }
    });
}

pub(crate) fn on_focus_shell(ui: &mut AppState, focused: bool, tx: &mut Tx) {
    let ui_changed = ui.dispatch(emumble_app::state::UiAction::SetWindowFocused(focused));
    let preview_paused = ui.is_local_preview_effectively_paused();
    let ptt_handled = with_runtime(|runtime| {
        if let Some(services) = &runtime.services {
            services.vdo_media.set_local_preview_paused(preview_paused);
            return services.ptt.handle_focus_change(focused);
        }
        false
    })
    .unwrap_or(false);
    if ptt_handled && !ui_changed {
        tx.live_only();
    }
}

pub(crate) fn on_visibility_shell(ui: &mut AppState, visible: bool, _tx: &mut Tx) {
    ui.dispatch(emumble_app::state::UiAction::SetWindowVisible(visible));
    let preview_paused = ui.is_local_preview_effectively_paused();
    let _ = with_runtime(|runtime| {
        if let Some(services) = &runtime.services {
            services.vdo_media.set_local_preview_paused(preview_paused);
        }
    });
}

pub(crate) fn should_defer_close(minimize_to_tray: bool, tray_installed: bool) -> bool {
    minimize_to_tray && tray_installed
}

pub(crate) fn on_close_request_shell(ui: &mut AppState, _tx: &mut Tx) -> CloseResponse {
    let tray_installed = with_runtime_ref(|runtime| {
        runtime
            .tray
            .lock()
            .map(|tray| tray.is_installed())
            .unwrap_or(false)
    })
    .unwrap_or(false);
    if should_defer_close(ui.settings.ui.minimize_to_tray_on_close, tray_installed) {
        ui.dispatch(emumble_app::state::UiAction::SetWindowVisible(false));
        let preview_paused = ui.is_local_preview_effectively_paused();
        let _ = with_runtime_ref(|runtime| {
            if let Some(services) = &runtime.services {
                services.vdo_media.set_local_preview_paused(preview_paused);
            }
            if let Some(handle) = runtime.app_handle_slot.get() {
                handle.hide();
            }
        });
        CloseResponse::Defer
    } else {
        CloseResponse::Close
    }
}

pub(crate) fn shutdown_shell() {
    if let Some(runtime) = take_runtime() {
        runtime.shutdown();
    }
}

pub(crate) fn on_quit_shell(_ui: &mut AppState, _tx: &mut Tx) {
    shutdown_shell();
}

pub(crate) fn on_popup_menu_shell(
    ui: &mut AppState,
    request: rune::PopupMenuRequest,
    _tx: &mut Tx,
) {
    ui.open_popup_menu(request);
}

pub(crate) fn view_shell(ui: &AppState, cx: &mut Cx<AppState>) -> El {
    state::theme::set_system_dark(cx.system_dark());
    with_runtime_ref(|runtime| state::render_with_frames(ui, Some(&runtime.frames)))
        .unwrap_or_else(|| state::render(ui))
}
