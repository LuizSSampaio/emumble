use emumble_core::config::{CustomTheme, ThemeAppearance, ThemeChoice, UiSettings, UiTheme};

use super::*;
use crate::state::AppState;

fn custom_with_hex(id: &str, bg: &str, accent: &str, appearance: ThemeAppearance) -> CustomTheme {
    let mut theme = template_theme(id, id, appearance);
    theme.colors.bg = bg.to_owned();
    theme.accents[0] = accent.to_owned();
    theme
}

#[test]
fn resolves_theme_darkness_native_scheme_and_density() {
    assert!(resolve_dark(UiTheme::Dark, false));
    assert!(!resolve_dark(UiTheme::Light, true));
    assert!(resolve_dark(UiTheme::System, true));
    assert!(!resolve_dark(UiTheme::System, false));
    assert_eq!(color_scheme_for(UiTheme::Dark), ColorScheme::Dark);
    assert_eq!(color_scheme_for(UiTheme::Light), ColorScheme::Light);
    assert_eq!(color_scheme_for(UiTheme::System), ColorScheme::System);
    assert!(scale_space(UiDensity::Compact, 12.0) < scale_space(UiDensity::Standard, 12.0));
    assert_eq!(scale_space(UiDensity::Standard, 12.0), 12.0);
    assert!(parse_shortcut("Ctrl+Shift+P").is_some());
    assert!(parse_shortcut("definitely not a key").is_none());
}

#[test]
fn custom_theme_resolves_tokens_accents_and_appearance() {
    let custom = custom_with_hex("ocean", "#010203", "#aabbcc", ThemeAppearance::Light);
    custom.validate().expect("template theme valid");
    let mut state = AppState {
        custom_themes: vec![custom.clone()],
        ..Default::default()
    };
    state.settings.ui.theme = UiTheme::Dark;
    state.settings.ui.custom_theme = Some("ocean".to_owned());
    set_system_dark(false);
    assert!(!activate(&state));
    assert_eq!(current_theme().bg, rune::hex("#010203").unwrap());
    assert_eq!(current_accent(0), rune::hex("#aabbcc").unwrap());
    assert_eq!(current_accent(6), rune::hex("#aabbcc").unwrap());
    assert_eq!(
        color_scheme_for_selection(&state.settings.ui, &state.custom_themes),
        ColorScheme::Light
    );
}

#[test]
fn hover_preview_overrides_active_theme_and_missing_custom_falls_back() {
    let mut state = AppState {
        custom_themes: vec![
            custom_with_hex("one", "#010101", "#111111", ThemeAppearance::Dark),
            custom_with_hex("two", "#fefefe", "#222222", ThemeAppearance::Light),
        ],
        ..Default::default()
    };
    state.settings.ui.custom_theme = Some("one".to_owned());
    activate(&state);
    assert_eq!(current_theme().bg, rune::hex("#010101").unwrap());

    state.theme_preview = Some(ThemeChoice::Custom("two".to_owned()));
    assert!(!activate(&state));
    assert_eq!(current_theme().bg, rune::hex("#fefefe").unwrap());
    assert_eq!(current_accent(0), rune::hex("#222222").unwrap());

    state.theme_preview = Some(ThemeChoice::Builtin(UiTheme::Dark));
    activate(&state);
    assert_eq!(current_theme().bg, tok::theme(true).bg);

    state.theme_preview = None;
    state.settings.ui.custom_theme = Some("missing".to_owned());
    state.settings.ui.theme = UiTheme::Light;
    activate(&state);
    assert_eq!(current_theme().bg, tok::theme(false).bg);
    assert_eq!(
        color_scheme_for_selection(&state.settings.ui, &state.custom_themes),
        ColorScheme::Light
    );

    let ui = UiSettings {
        theme: UiTheme::System,
        custom_theme: Some("two".to_owned()),
        ..Default::default()
    };
    assert_eq!(
        color_scheme_for_selection(&ui, &state.custom_themes),
        ColorScheme::Light
    );
}
