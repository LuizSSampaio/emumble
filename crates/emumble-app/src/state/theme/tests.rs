use emumble_core::config::{ColorScheme, ThemeVariantKind, UiSettings, UiTheme};

use super::*;
use crate::state::AppState;

fn scheme_with_hex(
    id: &str,
    dark_bg: &str,
    dark_accent: &str,
    light_bg: &str,
    light_accent: &str,
) -> ColorScheme {
    let mut scheme = template_color_scheme(id, id);
    scheme.dark.colors.bg = dark_bg.to_owned();
    scheme.dark.accents[0] = dark_accent.to_owned();
    scheme.light.colors.bg = light_bg.to_owned();
    scheme.light.accents[0] = light_accent.to_owned();
    scheme
}

#[test]
fn resolves_theme_darkness_native_scheme_and_density() {
    assert!(resolve_dark(UiTheme::Dark, false));
    assert!(!resolve_dark(UiTheme::Light, true));
    assert!(resolve_dark(UiTheme::System, true));
    assert!(!resolve_dark(UiTheme::System, false));
    assert_eq!(color_scheme_for(UiTheme::Dark), NativeColorScheme::Dark);
    assert_eq!(color_scheme_for(UiTheme::Light), NativeColorScheme::Light);
    assert_eq!(color_scheme_for(UiTheme::System), NativeColorScheme::System);
    assert!(scale_space(UiDensity::Compact, 12.0) < scale_space(UiDensity::Standard, 12.0));
    assert_eq!(scale_space(UiDensity::Standard, 12.0), 12.0);
    assert!(parse_shortcut("Ctrl+Shift+P").is_some());
    assert!(parse_shortcut("definitely not a key").is_none());
}

#[test]
fn color_scheme_selects_variant_from_active_theme() {
    let scheme = scheme_with_hex("ocean", "#010203", "#aabbcc", "#fefefe", "#112233");
    scheme.validate().expect("template scheme valid");
    let mut state = AppState {
        color_schemes: vec![scheme],
        ..Default::default()
    };
    state.settings.ui.theme = UiTheme::Dark;
    state.settings.ui.color_scheme = Some("ocean".to_owned());
    set_system_dark(false);
    assert!(activate(&state));
    assert_eq!(current_theme().bg, rune::hex("#010203").unwrap());
    assert_eq!(current_accent(0), rune::hex("#aabbcc").unwrap());
    assert_eq!(current_accent(6), rune::hex("#aabbcc").unwrap());

    state.settings.ui.theme = UiTheme::Light;
    assert!(!activate(&state));
    assert_eq!(current_theme().bg, rune::hex("#fefefe").unwrap());
    assert_eq!(current_accent(0), rune::hex("#112233").unwrap());

    state.settings.ui.theme = UiTheme::System;
    set_system_dark(true);
    assert!(activate(&state));
    assert_eq!(current_theme().bg, rune::hex("#010203").unwrap());
    set_system_dark(false);
    assert!(!activate(&state));
    assert_eq!(current_theme().bg, rune::hex("#fefefe").unwrap());
    assert_eq!(
        color_scheme_for_selection(&state.settings.ui),
        NativeColorScheme::System
    );
}

#[test]
fn hover_preview_overrides_active_appearance_and_missing_scheme_falls_back() {
    let mut state = AppState {
        color_schemes: vec![
            scheme_with_hex("one", "#010101", "#111111", "#101010", "#121212"),
            scheme_with_hex("two", "#fefefe", "#222222", "#fdfdfd", "#232323"),
        ],
        ..Default::default()
    };
    state.settings.ui.theme = UiTheme::Dark;
    state.settings.ui.color_scheme = Some("one".to_owned());
    activate(&state);
    assert_eq!(current_theme().bg, rune::hex("#010101").unwrap());

    state.appearance_preview = Some(AppearanceChoice {
        theme: UiTheme::Light,
        color_scheme: Some("two".to_owned()),
    });
    assert!(!activate(&state));
    assert_eq!(current_theme().bg, rune::hex("#fdfdfd").unwrap());
    assert_eq!(current_accent(0), rune::hex("#232323").unwrap());

    state.appearance_preview = Some(AppearanceChoice {
        theme: UiTheme::Dark,
        color_scheme: None,
    });
    activate(&state);
    assert_eq!(current_theme().bg, tok::theme(true).bg);

    state.appearance_preview = None;
    state.settings.ui.color_scheme = Some("missing".to_owned());
    state.settings.ui.theme = UiTheme::Light;
    activate(&state);
    assert_eq!(current_theme().bg, tok::theme(false).bg);
    assert_eq!(
        color_scheme_for_selection(&state.settings.ui),
        NativeColorScheme::Light
    );

    let ui = UiSettings {
        theme: UiTheme::System,
        color_scheme: Some("two".to_owned()),
        ..Default::default()
    };
    assert_eq!(color_scheme_for_selection(&ui), NativeColorScheme::System);
}

#[test]
fn bundled_color_scheme_resolves_and_prefers_custom_override() {
    let scheme = emumble_core::config::builtin_color_scheme("catppuccin").expect("catppuccin");
    let mut state = AppState::default();
    state.settings.ui.color_scheme = Some("catppuccin".to_owned());
    state.settings.ui.theme = UiTheme::Dark;
    set_system_dark(false);
    assert!(activate(&state));
    assert_eq!(
        current_theme().bg,
        rune::hex(&scheme.dark.colors.bg).unwrap()
    );
    assert_eq!(
        current_accent(0),
        rune::hex(&scheme.dark.accents[0]).unwrap()
    );

    state.settings.ui.theme = UiTheme::Light;
    assert!(!activate(&state));
    assert_eq!(
        current_theme().bg,
        rune::hex(&scheme.light.colors.bg).unwrap()
    );
    assert_eq!(
        current_accent(0),
        rune::hex(&scheme.light.accents[0]).unwrap()
    );

    state.color_schemes = vec![scheme_with_hex(
        "catppuccin",
        "#010203",
        "#aabbcc",
        "#fefefe",
        "#112233",
    )];
    state.settings.ui.theme = UiTheme::Dark;
    assert!(activate(&state));
    assert_eq!(current_theme().bg, rune::hex("#010203").unwrap());
}

#[test]
fn template_color_scheme_populates_distinct_dark_and_light_variants() {
    let scheme = template_color_scheme("tpl", "Template");
    scheme.validate().expect("template valid");
    assert_eq!(scheme.dark.accents.len(), ACCENT_COUNT);
    assert_eq!(scheme.light.accents.len(), ACCENT_COUNT);
    assert_eq!(scheme.dark.colors.bg, tok::theme(true).bg.hex());
    assert_eq!(scheme.light.colors.bg, tok::theme(false).bg.hex());
    assert_eq!(ThemeVariantKind::for_dark(true), ThemeVariantKind::Dark);
    assert_eq!(ThemeVariantKind::for_dark(false), ThemeVariantKind::Light);
}
