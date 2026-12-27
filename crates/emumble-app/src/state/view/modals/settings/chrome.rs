//! Header, sidebar tabs, and footer chrome for the Settings popup.

use rune::tok::{self, type_};
use rune::{Align, Color, El, col, el, icon, row, text, text_input};

use super::super::super::super::theme;
use super::super::super::super::{AppState, SettingsTab, UiAction};
use super::super::super::icons;
use super::controls::{primary_button, secondary_button, space};
use super::tab_key;

pub(super) fn header(s: &AppState) -> El {
    let t = theme::current_theme();
    row()
        .key("settings-header")
        .w_full()
        .gap(space(tok::space::S3))
        .items_center()
        .justify_between()
        .px(space(24.0))
        .py(space(16.0))
        .child(
            col()
                .gap(2.0)
                .child(
                    text("Settings")
                        .key("settings-modal-title")
                        .font(type_::TITLE)
                        .color(t.text),
                )
                .child(
                    text("Audio, voice, screen share, interface, and update preferences")
                        .font(type_::LABEL)
                        .color(t.text_secondary),
                ),
        )
        .child(header_controls(s))
}

pub(super) fn header_controls(s: &AppState) -> El {
    let t = theme::current_theme();
    let search = text_input(s.settings_panel.search.edit(), type_::BODY)
        .key("settings-search-input")
        .label("Search settings")
        .single_line()
        .h(34.0)
        .grow(1.0)
        .min_w(0.0)
        .px(space(10.0))
        .align_y(Align::Center)
        .color(t.text)
        .placeholder("Search settings…", t.text_secondary)
        .on_edit(|s: &mut AppState| s.settings_panel.search.edit_mut());
    let mut box_el = row()
        .key("settings-search-box")
        .w(320.0)
        .h(34.0)
        .items_center()
        .gap(space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(t.bg)
        .border(1.0, t.card_border)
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
        .gap(space(tok::space::S2))
        .items_center()
        .child(box_el)
        .child(secondary_button(
            "settings-close-x-button",
            "Close",
            UiAction::CloseSettings,
        ))
}

pub(super) fn tab_item(tab: SettingsTab, active: bool) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let glyph = match tab {
        SettingsTab::AudioDevices => &icons::VOLUME,
        SettingsTab::VoiceTransmission => &icons::MIC,
        SettingsTab::ScreenShare => &icons::SCREEN_SHARE,
        SettingsTab::Interface => &icons::SETTINGS,
        SettingsTab::Updates => &icons::REFRESH,
    };
    el().key(format!("settings-tab-{}", tab_key(tab)))
        .role("tab")
        .label(tab.label())
        .checked(active)
        .focusable(true)
        .w_full()
        .px(space(tok::space::S3))
        .py(space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(if active { t.card } else { Color::TRANSPARENT })
        .border(1.0, if active { accent } else { Color::TRANSPARENT })
        .hover(t.hover)
        .press(t.press)
        .on_press(move |s: &mut AppState| {
            s.dispatch(UiAction::SelectSettingsTab(tab));
        })
        .child(
            row()
                .gap(space(tok::space::S2))
                .items_center()
                .child(el().size(6.0, 6.0).radius(3.0).fill(if active {
                    accent
                } else {
                    t.text_secondary
                }))
                .child(
                    icon(glyph, 14.0)
                        .key(format!("settings-tab-{}-icon", tab_key(tab)))
                        .color(if active { accent } else { t.text_secondary }),
                )
                .child(
                    text(tab.label().to_owned())
                        .font(type_::LABEL)
                        .color(if active { t.text } else { t.text_secondary }),
                ),
        )
}

pub(super) fn render_footer(s: &AppState) -> El {
    let t = theme::current_theme();
    let panel = &s.settings_panel;
    let status = if let Some(err) = &panel.save_error {
        text(err.clone())
            .key("settings-save-error")
            .font(type_::LABEL)
            .color(theme::current_accent(2))
    } else if panel.dirty {
        text("Unsaved changes")
            .key("settings-dirty-status")
            .font(type_::LABEL)
            .color(theme::current_accent(3))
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
        .px(space(24.0))
        .py(space(16.0))
        .items_center()
        .justify_between()
        .child(status)
        .child(
            row()
                .gap(space(tok::space::S2))
                .items_center()
                .child(secondary_button(
                    "settings-reset-button",
                    "Reset",
                    UiAction::ResetSettingsDraft,
                ))
                .child(secondary_button(
                    "settings-close-button",
                    "Close",
                    UiAction::CloseSettings,
                ))
                .child(primary_button(
                    "settings-save-button",
                    "Save Settings",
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
