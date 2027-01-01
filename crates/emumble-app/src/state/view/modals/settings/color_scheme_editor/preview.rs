//! Live preview, contrast feedback, and preset picker for the color scheme editor.

use emumble_core::config::{ThemeVariant, builtin_color_schemes};
use rune::tok::{self, type_};
use rune::{Color, El, col, el, row, text};

use super::super::controls::{secondary_button_enabled, space};
use crate::state::theme;
use crate::state::{ColorSchemeEditorState, UiAction, contrast_report};

pub(super) fn presets_field(editor: &ColorSchemeEditorState) -> Option<El> {
    if editor.original_id.is_some() {
        return None;
    }
    let t = theme::current_theme();
    let mut entries = vec![("default".to_owned(), "Default".to_owned())];
    for scheme in builtin_color_schemes() {
        entries.push((scheme.id.clone(), scheme.name.clone()));
    }
    let mut grid = col()
        .key("color-scheme-editor-presets")
        .w_full()
        .gap(space(tok::space::S2))
        .child(
            text("Start from a preset")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    for chunk in entries.chunks(3) {
        let mut row_el = row().w_full().gap(space(tok::space::S2));
        for (id, name) in chunk {
            row_el = row_el.child(secondary_button_enabled(
                &format!("color-scheme-editor-preset-{id}"),
                name,
                UiAction::ColorSchemeEditorApplyPreset(id.clone()),
                editor.can_apply_preset(id),
            ));
        }
        grid = grid.child(row_el);
    }
    Some(grid)
}

pub(super) fn preview_card(editor: &ColorSchemeEditorState) -> El {
    let t = theme::current_theme();
    let variant = editor.active_variant();
    let bg = token(variant, "bg", t.bg);
    let card = token(variant, "card", t.card);
    let border = token(variant, "card_border", t.card_border);
    let text_color = token(variant, "text", t.text);
    let secondary = token(variant, "text_secondary", t.text_secondary);
    let mut accents = row()
        .key("color-scheme-editor-preview-accents")
        .w_full()
        .gap(space(tok::space::S1));
    for idx in 0..variant.accents.len() {
        let fill = variant
            .accents
            .get(idx)
            .and_then(|value| rune::hex(value.as_str()))
            .unwrap_or(t.control_track);
        accents = accents.child(
            el().key(format!("color-scheme-editor-preview-accent-{idx}"))
                .size(18.0, 18.0)
                .radius(9.0)
                .fill(fill)
                .border(1.0, border),
        );
    }
    col()
        .key("color-scheme-editor-preview")
        .w_full()
        .gap(2.0)
        .child(
            text("Variant preview")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(
            col()
                .key("color-scheme-editor-preview-surface")
                .w_full()
                .padding(space(tok::space::S3))
                .gap(space(tok::space::S2))
                .radius(tok::radius::MD)
                .fill(bg)
                .border(1.0, border)
                .child(
                    col()
                        .key("color-scheme-editor-preview-card")
                        .w_full()
                        .padding(space(tok::space::S2))
                        .gap(2.0)
                        .radius(tok::radius::SM)
                        .fill(card)
                        .border(1.0, border)
                        .child(
                            text("Primary text")
                                .key("color-scheme-editor-preview-text")
                                .font(type_::LABEL)
                                .color(text_color),
                        )
                        .child(
                            text("Secondary text")
                                .key("color-scheme-editor-preview-secondary")
                                .font(type_::LABEL)
                                .color(secondary),
                        ),
                )
                .child(accents),
        )
}

pub(super) fn contrast_row(editor: &ColorSchemeEditorState) -> El {
    let t = theme::current_theme();
    let variant = editor.active_variant();
    let bg = variant.colors.get("bg").unwrap_or_default();
    let line = |key: &str, label: &str, output: &str| {
        let fg = variant.colors.get(key).unwrap_or_default();
        let (summary, color) = match contrast_report(fg, bg) {
            Some(report) => (
                format!("{label}: {:.2}:1 ({})", report.ratio, report.grade.label()),
                if report.grade.meets_aa() {
                    t.text_secondary
                } else {
                    theme::current_accent(2)
                },
            ),
            None => (
                format!("{label}: enter valid #rrggbb colors"),
                t.text_secondary,
            ),
        };
        text(summary)
            .key(format!("color-scheme-editor-contrast-{output}"))
            .font(type_::LABEL)
            .color(color)
            .wrap_anywhere()
    };
    col()
        .key("color-scheme-editor-contrast")
        .w_full()
        .gap(2.0)
        .child(
            text("Contrast (text on background)")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(line("text", "Primary text", "text"))
        .child(line("text_secondary", "Secondary text", "secondary"))
}

fn token(variant: &ThemeVariant, key: &str, fallback: Color) -> Color {
    variant
        .colors
        .get(key)
        .and_then(rune::hex)
        .unwrap_or(fallback)
}
