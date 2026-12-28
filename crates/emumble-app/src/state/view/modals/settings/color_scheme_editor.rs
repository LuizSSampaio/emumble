//! Inline color scheme editor section shown inside Settings > Interface.

use emumble_core::config::{ThemeColors, ThemeVariantKind};
use rune::tok::{self, type_};
use rune::{El, col, row, text, text_input};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};
use super::controls::{
    Filter, choice_button, primary_button, secondary_button, section as controls_section, space,
};
use crate::state::ColorSchemeEditorState;

pub(super) fn section(s: &AppState, filter: &Filter) -> Option<El> {
    let editor = s.color_scheme_editor.as_ref()?;
    if filter.is_active()
        && !filter.matches(&[
            "theme", "color", "scheme", "custom", "editor", "palette", "dark", "light", "json",
        ])
    {
        return None;
    }
    let title = if editor.original_id.is_some() {
        "Edit Color Scheme"
    } else {
        "New Color Scheme"
    };
    let mut rows = vec![
        Some(name_field(editor)),
        Some(variant_field(editor)),
        Some(colors_field(editor)),
        Some(accents_field(editor)),
    ];
    if let Some(err) = &editor.error {
        rows.push(Some(
            text(err.clone())
                .key("color-scheme-editor-error")
                .font(type_::LABEL)
                .color(theme::current_accent(2))
                .wrap(),
        ));
    }
    rows.push(Some(actions_row(editor)));
    controls_section("settings-color-scheme-editor-section", title, rows)
}

fn name_field(editor: &ColorSchemeEditorState) -> El {
    let t = theme::current_theme();
    let input = text_input(&editor.name_buf.edit, type_::BODY)
        .key("color-scheme-editor-name")
        .label("Color scheme name")
        .single_line()
        .w_full()
        .h(32.0)
        .px(space(tok::space::S2))
        .radius(tok::radius::SM)
        .color(t.text)
        .fill(t.bg)
        .border(1.0, t.card_border)
        .focus_border(theme::current_accent(4))
        .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
            Some(&mut s.color_scheme_editor.as_mut()?.name_buf.edit)
        }))
        .on_input_change(|s: &mut AppState, _| {
            if let Some(editor) = s.color_scheme_editor.as_mut() {
                editor.sync_name();
            }
        });
    col()
        .key("color-scheme-editor-name-field")
        .w_full()
        .gap(2.0)
        .child(
            text("Color scheme name")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(input)
}

fn variant_field(editor: &ColorSchemeEditorState) -> El {
    let t = theme::current_theme();
    row()
        .key("color-scheme-editor-variant-field")
        .w_full()
        .gap(space(tok::space::S2))
        .items_center()
        .child(
            text("Editing variant")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(choice_button(
            "color-scheme-editor-variant-dark",
            "Dark",
            editor.variant == ThemeVariantKind::Dark,
            UiAction::SetColorSchemeEditorVariant(ThemeVariantKind::Dark),
        ))
        .child(choice_button(
            "color-scheme-editor-variant-light",
            "Light",
            editor.variant == ThemeVariantKind::Light,
            UiAction::SetColorSchemeEditorVariant(ThemeVariantKind::Light),
        ))
}

fn colors_field(editor: &ColorSchemeEditorState) -> El {
    let mut grid = col()
        .key("color-scheme-editor-colors")
        .w_full()
        .gap(space(tok::space::S2));
    for (chunk_idx, chunk) in ThemeColors::FIELDS.chunks(2).enumerate() {
        let mut row_el = row().w_full().gap(space(tok::space::S2));
        for (offset, &(key, label)) in chunk.iter().enumerate() {
            row_el = row_el.child(color_field(editor, chunk_idx * 2 + offset, key, label));
        }
        grid = grid.child(row_el);
    }
    grid
}

fn color_field(editor: &ColorSchemeEditorState, idx: usize, key: &str, label: &str) -> El {
    let t = theme::current_theme();
    let input = text_input(&editor.color_bufs[idx].edit, type_::MONO_CAPTION.mono())
        .key(format!("color-scheme-editor-color-{key}"))
        .label(format!("{label} hex color"))
        .single_line()
        .w_full()
        .h(30.0)
        .px(space(tok::space::S2))
        .radius(tok::radius::SM)
        .color(t.text)
        .placeholder("#rrggbb", t.text_secondary)
        .fill(t.bg)
        .border(1.0, t.card_border)
        .focus_border(theme::current_accent(4))
        .on_edit_opt(rune::edit_access_opt(move |s: &mut AppState| {
            Some(
                &mut s
                    .color_scheme_editor
                    .as_mut()?
                    .color_bufs
                    .get_mut(idx)?
                    .edit,
            )
        }))
        .on_input_change(move |s: &mut AppState, _| {
            if let Some(editor) = s.color_scheme_editor.as_mut() {
                editor.sync_color(idx);
            }
        });
    col()
        .key(format!("color-scheme-editor-color-field-{key}"))
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(label.to_owned())
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(input)
}

fn accents_field(editor: &ColorSchemeEditorState) -> El {
    let mut grid = col()
        .key("color-scheme-editor-accents")
        .w_full()
        .gap(space(tok::space::S2));
    let indices: Vec<usize> = (0..editor.accent_bufs.len()).collect();
    for chunk in indices.chunks(3) {
        let mut row_el = row().w_full().gap(space(tok::space::S2));
        for &idx in chunk {
            row_el = row_el.child(accent_field(editor, idx));
        }
        grid = grid.child(row_el);
    }
    grid
}

fn accent_field(editor: &ColorSchemeEditorState, idx: usize) -> El {
    let t = theme::current_theme();
    let input = text_input(&editor.accent_bufs[idx].edit, type_::MONO_CAPTION.mono())
        .key(format!("color-scheme-editor-accent-{idx}"))
        .label(format!("Accent {} hex color", idx + 1))
        .single_line()
        .w_full()
        .h(30.0)
        .px(space(tok::space::S2))
        .radius(tok::radius::SM)
        .color(t.text)
        .placeholder("#rrggbb", t.text_secondary)
        .fill(t.bg)
        .border(1.0, t.card_border)
        .focus_border(theme::current_accent(4))
        .on_edit_opt(rune::edit_access_opt(move |s: &mut AppState| {
            Some(
                &mut s
                    .color_scheme_editor
                    .as_mut()?
                    .accent_bufs
                    .get_mut(idx)?
                    .edit,
            )
        }))
        .on_input_change(move |s: &mut AppState, _| {
            if let Some(editor) = s.color_scheme_editor.as_mut() {
                editor.sync_accent(idx);
            }
        });
    col()
        .key(format!("color-scheme-editor-accent-field-{idx}"))
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(format!("Accent {}", idx + 1))
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(input)
}

fn actions_row(editor: &ColorSchemeEditorState) -> El {
    let mut row_el = row()
        .key("color-scheme-editor-actions")
        .w_full()
        .gap(space(tok::space::S2))
        .items_center()
        .child(primary_button(
            "color-scheme-editor-save",
            "Save Color Scheme",
            UiAction::SaveColorScheme,
        ))
        .child(secondary_button(
            "color-scheme-editor-cancel",
            "Cancel",
            UiAction::CloseColorSchemeEditor,
        ));
    if let Some(id) = &editor.original_id {
        row_el = row_el.child(secondary_button(
            "color-scheme-editor-delete",
            "Delete Color Scheme",
            UiAction::DeleteColorScheme(id.clone()),
        ));
    }
    row_el
}
