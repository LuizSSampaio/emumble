//! Headless Rune tests for color scheme rendering, theme separation, and live preview.

use emumble_app::state::AppState;
use emumble_app::state::theme::AppearanceChoice;
use emumble_core::config::UiTheme;
use rune::{ColorScheme, Runtime};

use super::helpers::{click_key, element_keys, shell_runtime};
use support::*;

mod editor;
mod support;
mod tools;

#[test]
fn color_scheme_renders_variant_for_active_theme_and_native_scheme_follows_theme() {
    let mut state = AppState {
        color_schemes: vec![custom_scheme("ocean", "Ocean", "#010203", "#fefefe")],
        ..Default::default()
    };
    state.settings.ui.color_scheme = Some("ocean".to_owned());
    state.settings.ui.theme = UiTheme::Dark;
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    let dark_root = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    assert_eq!(dark_root.fill, rune::hex("#010203").unwrap());
    let icon = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("self-mute-icon"))
        .expect("mute icon");
    assert_eq!(icon.text_color, Some(rune::hex("#a1b2c3").unwrap()));

    rt.update(|ui, _| ui.settings.ui.theme = UiTheme::Light);
    rt.frame(1.0);
    let light_root = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    assert_eq!(light_root.fill, rune::hex("#fefefe").unwrap());
    let icon = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("self-mute-icon"))
        .expect("mute icon");
    assert_eq!(icon.text_color, Some(rune::hex("#c3b2a1").unwrap()));

    crate::app_shell::install_runtime(
        None,
        std::sync::Arc::new(std::sync::Mutex::new(
            emumble_app::tray::TrayController::new(),
        )),
        std::sync::Arc::new(std::sync::OnceLock::new()),
    );
    let mut polled = AppState {
        color_schemes: vec![custom_scheme("ocean", "Ocean", "#010203", "#fefefe")],
        ..Default::default()
    };
    polled.settings.ui.color_scheme = Some("ocean".to_owned());
    polled.settings.ui.theme = UiTheme::Light;
    let mut rt = Runtime::new(
        polled,
        crate::app_shell::view_shell,
        (1120.0, 720.0),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(crate::app_shell::poll_shell);
    rt.frame(0.0);
    assert_eq!(rt.host.window_color_scheme.take(), Some(ColorScheme::Light));
}

#[test]
fn bundled_schemes_are_listed_read_only_and_preview_on_hover() {
    let scheme = emumble_core::config::builtin_color_scheme("catppuccin").expect("catppuccin");
    let mut rt = shell_runtime(AppState::default());
    open_appearance(&mut rt);
    scroll_to_key(&mut rt, "settings-color-scheme-catppuccin");
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-color-scheme-catppuccin"));
    assert!(!keys.contains("settings-color-scheme-edit-catppuccin"));

    let rect = element_rect(&rt, "settings-color-scheme-catppuccin");
    rt.pointer_move(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    rt.frame(DT);
    rt.settle_all();
    rt.frame(0.0);
    let root = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    assert_eq!(root.fill, rune::hex(&scheme.dark.colors.bg).unwrap());

    click_key(&mut rt, "settings-color-scheme-catppuccin");
    assert_eq!(
        rt.state.settings_panel.draft.ui.color_scheme.as_deref(),
        Some("catppuccin")
    );
}

#[test]
fn hovering_theme_and_scheme_previews_independently() {
    let mut state = AppState {
        color_schemes: vec![
            custom_scheme("ocean", "Ocean", "#010203", "#fefefe"),
            custom_scheme("sunset", "Sunset", "#fedcba", "#abcdef"),
        ],
        ..Default::default()
    };
    state.settings.ui.theme = UiTheme::Dark;
    state.settings.ui.color_scheme = Some("ocean".to_owned());
    let mut rt = shell_runtime(state);
    open_appearance(&mut rt);

    scroll_to_key(&mut rt, "settings-color-scheme-sunset");
    let rect = element_rect(&rt, "settings-color-scheme-sunset");
    rt.pointer_move(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    rt.frame(DT);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(
        rt.state.appearance_preview,
        Some(AppearanceChoice {
            theme: UiTheme::Dark,
            color_scheme: Some("sunset".to_owned()),
        })
    );
    let root = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    assert_eq!(root.fill, rune::hex("#fedcba").unwrap());

    rt.pointer_move(4.0, 4.0);
    rt.frame(DT);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(rt.state.appearance_preview, None);
    let root = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    assert_eq!(root.fill, rune::hex("#010203").unwrap());

    scroll_to_key(&mut rt, "settings-theme-light");
    let rect = element_rect(&rt, "settings-theme-light");
    rt.pointer_move(rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    rt.frame(DT);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(
        rt.state.appearance_preview,
        Some(AppearanceChoice {
            theme: UiTheme::Light,
            color_scheme: Some("ocean".to_owned()),
        })
    );
    let root = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("app-root"))
        .expect("root");
    assert_eq!(root.fill, rune::hex("#fefefe").unwrap());
    assert!(
        !rt.state.settings_panel.dirty,
        "hover preview must not dirty settings"
    );

    click_key(&mut rt, "settings-theme-light");
    assert_eq!(rt.state.settings_panel.draft.ui.theme, UiTheme::Light);
    assert_eq!(
        rt.state.settings_panel.draft.ui.color_scheme.as_deref(),
        Some("ocean")
    );
    assert!(element_keys(&rt).contains("settings-ui-color-scheme"));
}
