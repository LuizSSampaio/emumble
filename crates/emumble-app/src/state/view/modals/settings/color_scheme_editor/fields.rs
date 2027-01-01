//! Name, semantic color, and accent input fields with live color swatches.

use emumble_core::config::ThemeColors;
use rune::tok::{self, type_};
use rune::{El, col, el, row, text, text_input};

use super::super::controls::space;
use crate::state::theme;
use crate::state::view::context_menu::attach_text_edit_menu;
use crate::state::{AppState, ColorSchemeEditorState};

pub(super) fn name_field(editor: &ColorSchemeEditorState) -> El {
    let t = theme::current_theme();
    let input = attach_text_edit_menu(
        text_input(&editor.name_buf.edit, type_::BODY)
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
            }),
        |s| Some(&mut s.color_scheme_editor.as_mut()?.name_buf.edit),
        |s| {
            if let Some(editor) = s.color_scheme_editor.as_mut() {
                editor.sync_name();
            }
        },
    );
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

pub(super) fn colors_field(editor: &ColorSchemeEditorState) -> El {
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
    let value = &editor.color_bufs[idx].edit.text;
    let input = attach_text_edit_menu(
        text_input(&editor.color_bufs[idx].edit, type_::MONO_CAPTION.mono())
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
            }),
        move |s| {
            Some(
                &mut s
                    .color_scheme_editor
                    .as_mut()?
                    .color_bufs
                    .get_mut(idx)?
                    .edit,
            )
        },
        move |s| {
            if let Some(editor) = s.color_scheme_editor.as_mut() {
                editor.sync_color(idx);
            }
        },
    );
    col()
        .key(format!("color-scheme-editor-color-field-{key}"))
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(label_row(
            label,
            format!("color-scheme-editor-color-swatch-{key}"),
            value,
        ))
        .child(input)
}

pub(super) fn accents_field(editor: &ColorSchemeEditorState) -> El {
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
    let value = &editor.accent_bufs[idx].edit.text;
    let input = attach_text_edit_menu(
        text_input(&editor.accent_bufs[idx].edit, type_::MONO_CAPTION.mono())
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
            }),
        move |s| {
            Some(
                &mut s
                    .color_scheme_editor
                    .as_mut()?
                    .accent_bufs
                    .get_mut(idx)?
                    .edit,
            )
        },
        move |s| {
            if let Some(editor) = s.color_scheme_editor.as_mut() {
                editor.sync_accent(idx);
            }
        },
    );
    col()
        .key(format!("color-scheme-editor-accent-field-{idx}"))
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(label_row(
            &format!("Accent {}", idx + 1),
            format!("color-scheme-editor-accent-swatch-{idx}"),
            value,
        ))
        .child(input)
}

fn label_row(label: &str, swatch_key: String, value: &str) -> El {
    let t = theme::current_theme();
    let (fill, border) = match rune::hex(value) {
        Some(color) => (color, t.card_border),
        None => (t.control_off, theme::current_accent(2)),
    };
    row()
        .items_center()
        .gap(4.0)
        .child(
            el().key(swatch_key)
                .size(14.0, 14.0)
                .radius(4.0)
                .fill(fill)
                .border(1.0, border)
                .a11y_hidden(),
        )
        .child(
            text(label.to_owned())
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
}
