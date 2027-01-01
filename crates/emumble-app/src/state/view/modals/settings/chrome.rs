//! Header, search box, and save footer chrome for the Settings popup.

use rune::tok::{self, type_};
use rune::{Align, El, col, el, icon, row, text, text_input};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};
use super::super::super::icons;
use super::controls::{primary_button, secondary_button, secondary_button_enabled, space};

pub(super) fn header(s: &AppState) -> El {
    let t = theme::current_theme();
    row()
        .key("settings-header")
        .w_full()
        .min_w(0.0)
        .gap(space(tok::space::S3))
        .items_center()
        .justify_between()
        .flex_wrap()
        .px(space(24.0))
        .py(space(16.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Settings")
                        .key("settings-modal-title")
                        .font(type_::TITLE)
                        .color(t.text)
                        .truncate(),
                )
                .child(
                    text("Personalize emumble and tune how you sound, look, and connect")
                        .key("settings-modal-subtitle")
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .wrap_anywhere(),
                ),
        )
        .child(header_controls(s))
}

pub(super) fn header_controls(s: &AppState) -> El {
    let t = theme::current_theme();
    let search = super::super::super::context_menu::attach_text_edit_menu(
        text_input(s.settings_panel.search.edit(), type_::BODY)
            .key("settings-search-input")
            .label("Search settings")
            .single_line()
            .h(34.0)
            .grow(1.0)
            .min_w(0.0)
            .px(space(tok::space::S1))
            .align_y(Align::Center)
            .color(t.text)
            .placeholder("Search settings…", t.text_secondary)
            .on_edit(|s: &mut AppState| s.settings_panel.search.edit_mut()),
        |s| Some(s.settings_panel.search.edit_mut()),
        |_| {},
    );
    let mut box_el = row()
        .key("settings-search-box")
        .w(300.0)
        .max_w_full()
        .min_w(0.0)
        .h(34.0)
        .items_center()
        .gap(space(tok::space::S1))
        .pl(space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(t.bg)
        .border(1.0, t.card_border)
        .child(
            icon(&icons::SEARCH, 14.0)
                .key("settings-search-icon")
                .color(t.text_secondary),
        )
        .child(search);
    if !s.settings_panel.search.is_empty() {
        box_el = box_el.child(secondary_button(
            "settings-search-clear",
            "Clear",
            UiAction::ClearSettingsSearch,
        ));
    }
    row()
        .key("settings-header-actions")
        .shrink()
        .min_w(0.0)
        .gap(space(tok::space::S2))
        .items_center()
        .flex_wrap()
        .child(box_el)
        .child(secondary_button(
            "settings-close-x-button",
            "Close",
            UiAction::CloseSettings,
        ))
}

pub(super) fn render_footer(s: &AppState) -> El {
    let t = theme::current_theme();
    let panel = &s.settings_panel;
    let status = if let Some(err) = &panel.save_error {
        text(err.clone())
            .key("settings-save-error")
            .font(type_::LABEL)
            .color(theme::current_accent(2))
            .wrap_anywhere()
    } else if panel.dirty {
        row()
            .gap(space(tok::space::S1))
            .items_center()
            .child(
                el().size(6.0, 6.0)
                    .radius(3.0)
                    .fill(theme::current_accent(3)),
            )
            .child(
                text("Unsaved changes")
                    .key("settings-dirty-status")
                    .font(type_::LABEL)
                    .color(theme::current_accent(3)),
            )
    } else {
        row()
            .gap(space(tok::space::S1))
            .items_center()
            .child(
                icon(&icons::CHECK, 12.0)
                    .key("settings-saved-icon")
                    .color(theme::current_accent(4)),
            )
            .child(
                text("All changes saved")
                    .key("settings-saved-status")
                    .font(type_::LABEL)
                    .color(t.text_secondary),
            )
    };
    row()
        .key("settings-actions")
        .w_full()
        .min_w(0.0)
        .px(space(24.0))
        .py(space(16.0))
        .items_center()
        .justify_between()
        .flex_wrap()
        .child(status)
        .child(
            row()
                .min_w(0.0)
                .gap(space(tok::space::S2))
                .items_center()
                .flex_wrap()
                .child(secondary_button_enabled(
                    "settings-reset-button",
                    "Discard Changes",
                    UiAction::ResetSettingsDraft,
                    panel.dirty || panel.save_error.is_some() || panel.draft != s.settings,
                ))
                .child(secondary_button(
                    "settings-close-button",
                    "Close",
                    UiAction::CloseSettings,
                ))
                .child(primary_button(
                    "settings-save-button",
                    "Save Changes",
                    UiAction::SaveSettings,
                )),
        )
}

pub(super) fn divider(key: &str) -> El {
    el().key(key.to_owned())
        .w_full()
        .h(1.0)
        .fill(theme::current_theme().separator)
        .a11y_hidden()
}
