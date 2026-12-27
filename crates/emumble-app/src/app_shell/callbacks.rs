//! Rune lifecycle and input callbacks operating on the shell's `AppState`.

use emumble_app::state::{self, AppState};
use rune::{CloseResponse, Cx, El, KeyEvent, Mods, Tx};

use super::{take_runtime, with_runtime, with_runtime_ref};

pub(crate) fn on_key_capture_shell(_ui: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    with_runtime(|runtime| {
        if let Some(services) = &runtime.services
            && services.ptt.handle_key_down(ev, tx)
        {
            tx.live_only();
            return true;
        }
        false
    })
    .unwrap_or(false)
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

pub(crate) fn on_focus_shell(_ui: &mut AppState, focused: bool, tx: &mut Tx) {
    let _ = with_runtime(|runtime| {
        if let Some(services) = &runtime.services
            && services.ptt.handle_focus_change(focused)
        {
            tx.live_only();
        }
    });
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
    if ui.settings.ui.minimize_to_tray_on_close && tray_installed {
        let _ = with_runtime_ref(|runtime| {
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
    let Some(mut runtime) = take_runtime() else {
        return;
    };
    if let Some(services) = &runtime.services {
        services.ptt.shutdown();
    }
    if let Ok(mut tray) = runtime.tray.lock() {
        tray.detach();
    }
    if let Some(mut bridge) = runtime.bridge.take() {
        bridge.shutdown();
    }
    runtime.services = None;
}

pub(crate) fn on_quit_shell(_ui: &mut AppState, _tx: &mut Tx) {
    shutdown_shell();
}

pub(crate) fn view_shell(ui: &AppState, _cx: &mut Cx<AppState>) -> El {
    with_runtime_ref(|runtime| state::render_with_frames(ui, Some(&runtime.frames)))
        .unwrap_or_else(|| state::render(ui))
}
