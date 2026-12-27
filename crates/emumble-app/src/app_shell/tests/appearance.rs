use std::sync::{Arc, Mutex, OnceLock};

use emumble_app::state::AppState;
use emumble_app::tray::TrayController;
use emumble_core::config::{UiDensity, UiTheme};
use rune::{ColorScheme, Env, Runtime};

use super::helpers::shell_runtime;

#[test]
fn theme_and_density_settings_change_rendered_shell() {
    let mut dark = shell_runtime(AppState::default());
    dark.frame(0.0);
    let dark_root = dark
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    let dark_bar = dark
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("top-action-bar"))
        .expect("bar");

    let mut light_state = AppState::default();
    light_state.settings.ui.theme = UiTheme::Light;
    let mut light = shell_runtime(light_state);
    light.frame(0.0);
    let light_root = light
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    assert_ne!(dark_root.fill, light_root.fill);
    assert_eq!(light_root.fill, rune::tok::theme(false).bg);

    let mut compact_state = AppState::default();
    compact_state.settings.ui.density = UiDensity::Compact;
    let mut compact = shell_runtime(compact_state);
    compact.frame(0.0);
    let compact_bar = compact
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("top-action-bar"))
        .expect("bar");
    assert!(
        compact_bar.rect[3] < dark_bar.rect[3],
        "compact density should reduce bar height: {} vs {}",
        compact_bar.rect[3],
        dark_bar.rect[3]
    );
}

#[test]
fn theme_setting_syncs_native_color_scheme_through_shell_poll() {
    crate::app_shell::install_runtime(
        None,
        Arc::new(Mutex::new(TrayController::new())),
        Arc::new(OnceLock::new()),
    );
    let mut rt = Runtime::new(
        AppState::default(),
        crate::app_shell::view_shell,
        (1120.0, 720.0),
        Env::new(true, 1.0),
    );
    rt.poll = Some(crate::app_shell::poll_shell);
    rt.frame(0.0);
    assert_eq!(rt.host.window_color_scheme.take(), Some(ColorScheme::Dark));
    rt.update(|ui, _| ui.settings.ui.theme = UiTheme::Light);
    rt.frame(1.0);
    assert_eq!(rt.host.window_color_scheme.take(), Some(ColorScheme::Light));
    rt.update(|ui, _| ui.settings.ui.theme = UiTheme::System);
    rt.frame(2.0);
    assert_eq!(
        rt.host.window_color_scheme.take(),
        Some(ColorScheme::System)
    );
}

#[test]
fn minimize_to_tray_close_decision_respects_setting_and_tray_availability() {
    assert!(super::super::callbacks::should_defer_close(true, true));
    assert!(!super::super::callbacks::should_defer_close(true, false));
    assert!(!super::super::callbacks::should_defer_close(false, true));
}
