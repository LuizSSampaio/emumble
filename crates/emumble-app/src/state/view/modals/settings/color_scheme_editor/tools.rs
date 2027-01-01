//! Variant switching and palette tool controls for the color scheme editor.

use emumble_core::config::ThemeVariantKind;
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::controls::{choice_button, secondary_button_enabled, space};
use crate::state::theme;
use crate::state::{ColorSchemeEditorState, UiAction};

pub(super) fn variant_field(editor: &ColorSchemeEditorState) -> El {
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

pub(super) fn variant_tools_row(editor: &ColorSchemeEditorState) -> El {
    let t = theme::current_theme();
    let copy_label = match editor.variant {
        ThemeVariantKind::Dark => "Copy Light to Dark",
        ThemeVariantKind::Light => "Copy Dark to Light",
    };
    row()
        .key("color-scheme-editor-tools")
        .w_full()
        .gap(space(tok::space::S2))
        .items_center()
        .child(
            text("Variant tools")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(secondary_button_enabled(
            "color-scheme-editor-copy-other",
            copy_label,
            UiAction::ColorSchemeEditorCopyOtherVariant,
            editor.can_copy_other_variant(),
        ))
        .child(secondary_button_enabled(
            "color-scheme-editor-reset-variant",
            "Reset Variant",
            UiAction::ColorSchemeEditorResetVariant,
            editor.can_reset_variant(),
        ))
}
