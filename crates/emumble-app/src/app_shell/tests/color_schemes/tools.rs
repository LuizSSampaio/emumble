//! Headless Rune tests for scheme editor swatches, preview, contrast, and tools.

use emumble_app::state::AppState;
use emumble_core::config::{ThemeVariantKind, builtin_color_scheme};
use rune::{Color, Runtime};

use super::super::helpers::{click_key, element_keys, shell_runtime};
use super::support::*;

#[test]
fn editor_shows_live_swatches_preview_and_contrast_feedback() {
    let mut rt = shell_runtime(AppState::default());
    open_appearance(&mut rt);
    scroll_to_key(&mut rt, "settings-color-scheme-new");
    click_key(&mut rt, "settings-color-scheme-new");

    replace_text(&mut rt, "color-scheme-editor-color-bg", "#010203");
    replace_text(&mut rt, "color-scheme-editor-color-text", "#f8f8f8");
    replace_text(&mut rt, "color-scheme-editor-accent-0", "#112233");

    scroll_to_key(&mut rt, "color-scheme-editor-color-swatch-bg");
    assert_eq!(
        element_fill(&rt, "color-scheme-editor-color-swatch-bg"),
        rune::hex("#010203").expect("bg color")
    );
    assert_eq!(
        element_fill(&rt, "color-scheme-editor-color-swatch-text"),
        rune::hex("#f8f8f8").expect("text color")
    );
    assert_eq!(
        element_fill(&rt, "color-scheme-editor-accent-swatch-0"),
        rune::hex("#112233").expect("accent color")
    );

    scroll_to_key(&mut rt, "color-scheme-editor-preview");
    assert_eq!(
        element_fill(&rt, "color-scheme-editor-preview-surface"),
        rune::hex("#010203").expect("preview bg")
    );
    assert_eq!(
        element_text_color(&rt, "color-scheme-editor-preview-text"),
        Some(rune::hex("#f8f8f8").expect("preview text"))
    );

    let contrast = element_text(&rt, "color-scheme-editor-contrast-text");
    assert!(
        contrast.contains("Primary text") && contrast.contains("AAA"),
        "unexpected contrast line: {contrast}"
    );

    replace_text(&mut rt, "color-scheme-editor-color-bg", "bad");
    scroll_to_key(&mut rt, "color-scheme-editor-color-swatch-bg");
    assert_ne!(
        element_fill(&rt, "color-scheme-editor-color-swatch-bg"),
        rune::hex("#010203").expect("previous bg color")
    );
    let contrast = element_text(&rt, "color-scheme-editor-contrast-text");
    assert!(
        contrast.contains("enter valid"),
        "invalid colors should prompt for hex input: {contrast}"
    );
}

#[test]
fn editor_presets_copy_and_reset_tools_update_both_variants() {
    let nord = builtin_color_scheme("nord").expect("nord");
    let mut rt = shell_runtime(AppState::default());
    open_appearance(&mut rt);
    scroll_to_key(&mut rt, "settings-color-scheme-new");
    click_key(&mut rt, "settings-color-scheme-new");

    scroll_to_key(&mut rt, "color-scheme-editor-preset-nord");
    click_key(&mut rt, "color-scheme-editor-preset-nord");
    let editor = rt.state.color_scheme_editor.as_ref().expect("editor");
    assert_eq!(editor.dark, nord.dark);
    assert_eq!(editor.light, nord.light);
    assert_eq!(editor.name, "New Color Scheme");

    replace_text(&mut rt, "color-scheme-editor-color-bg", "#0a0b0c");
    scroll_to_key(&mut rt, "color-scheme-editor-variant-light");
    click_key(&mut rt, "color-scheme-editor-variant-light");
    let copy = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("color-scheme-editor-copy-other"))
        .expect("copy button");
    assert_eq!(copy.label.as_deref(), Some("Copy Dark to Light"));
    scroll_to_key(&mut rt, "color-scheme-editor-copy-other");
    click_key(&mut rt, "color-scheme-editor-copy-other");
    let editor = rt.state.color_scheme_editor.as_ref().expect("editor");
    assert_eq!(editor.variant, ThemeVariantKind::Light);
    assert_eq!(editor.light.colors.bg, "#0a0b0c");
    assert_eq!(editor.light.accents, editor.dark.accents);

    replace_text(&mut rt, "color-scheme-editor-color-bg", "#fefefe");
    scroll_to_key(&mut rt, "color-scheme-editor-reset-variant");
    click_key(&mut rt, "color-scheme-editor-reset-variant");
    let editor = rt.state.color_scheme_editor.as_ref().expect("editor");
    let template = emumble_app::state::theme::template_color_scheme("t", "T");
    assert_eq!(editor.light, template.light);
    assert_eq!(editor.dark.colors.bg, "#0a0b0c");

    replace_text(&mut rt, "color-scheme-editor-name", "Custom Nord");
    scroll_to_key(&mut rt, "color-scheme-editor-save");
    click_key(&mut rt, "color-scheme-editor-save");
    let id = rt.state.color_schemes[0].id.clone();
    scroll_to_key(&mut rt, &format!("settings-color-scheme-edit-{id}"));
    click_key(&mut rt, &format!("settings-color-scheme-edit-{id}"));
    assert!(!element_keys(&rt).contains("color-scheme-editor-presets"));
}

fn element_fill(rt: &Runtime<AppState>, key: &str) -> Color {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .fill
}

fn element_text(rt: &Runtime<AppState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .text
        .unwrap_or_default()
}

fn element_text_color(rt: &Runtime<AppState>, key: &str) -> Option<Color> {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .text_color
}
