//! Inline color scheme editor section shown inside Settings > Appearance.

use rune::tok::type_;
use rune::{El, row, text};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};
use super::controls::{
    Filter, primary_button, secondary_button, section as controls_section, space,
};
use crate::state::ColorSchemeEditorState;

mod fields;
mod preview;
mod tools;

use fields::{accents_field, colors_field, name_field};
use preview::{contrast_row, presets_field, preview_card};
use tools::{variant_field, variant_tools_row};

pub(super) fn section(s: &AppState, filter: &Filter) -> Option<El> {
    let editor = s.color_scheme_editor.as_ref()?;
    if filter.is_active()
        && !filter.matches(&[
            "theme", "color", "scheme", "custom", "editor", "palette", "dark", "light", "json",
            "preset", "contrast", "preview", "swatch", "copy", "reset", "wcag",
        ])
    {
        return None;
    }
    let title = if editor.original_id.is_some() {
        "Edit Color Scheme"
    } else {
        "New Color Scheme"
    };
    let mut rows = Vec::new();
    if let Some(presets) = presets_field(editor) {
        rows.push(Some(presets));
    }
    rows.push(Some(name_field(editor)));
    rows.push(Some(variant_field(editor)));
    rows.push(Some(variant_tools_row(editor)));
    rows.push(Some(preview_card(editor)));
    rows.push(Some(contrast_row(editor)));
    rows.push(Some(colors_field(editor)));
    rows.push(Some(accents_field(editor)));
    if let Some(err) = &editor.error {
        rows.push(Some(
            text(err.clone())
                .key("color-scheme-editor-error")
                .font(type_::LABEL)
                .color(theme::current_accent(2))
                .wrap_anywhere(),
        ));
    }
    rows.push(Some(actions_row(editor)));
    controls_section("settings-color-scheme-editor-section", title, rows)
}

fn actions_row(editor: &ColorSchemeEditorState) -> El {
    let mut row_el = row()
        .key("color-scheme-editor-actions")
        .w_full()
        .gap(space(rune::tok::space::S2))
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
