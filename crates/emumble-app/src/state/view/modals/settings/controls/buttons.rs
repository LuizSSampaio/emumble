//! Button, choice, and toggle builders for the Settings popup.

use rune::tok::{self, type_};
use rune::{Color, El, el, text};

use emumble_core::AppSettingsSnapshot;

use super::super::super::super::widgets::disabled;
use super::space;
use crate::state::{AppState, UiAction, theme};

pub(crate) fn choice_button(
    key: &str,
    label: impl Into<String>,
    selected: bool,
    action: UiAction,
) -> El {
    choice_button_enabled(key, label, selected, action, true)
}

pub(crate) fn choice_button_enabled(
    key: &str,
    label: impl Into<String>,
    selected: bool,
    action: UiAction,
    enabled: bool,
) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let label = label.into();
    let fill = if !enabled {
        disabled::fill()
    } else if selected {
        accent
    } else {
        t.control_track
    };
    let border = if !enabled {
        disabled::border()
    } else if selected {
        accent
    } else {
        t.card_border
    };
    let text_color = if !enabled {
        disabled::text()
    } else if selected {
        Color::WHITE
    } else {
        t.text
    };
    let el = el()
        .key(key.to_owned())
        .role("button")
        .label(label.clone())
        .min_w(0.0)
        .px(space(tok::space::S3))
        .py(space(tok::space::S1))
        .radius(tok::radius::SM)
        .clip_rounded(tok::radius::SM)
        .fill(fill)
        .border(1.0, border)
        .hover(if enabled && selected {
            accent
        } else if enabled {
            t.hover
        } else {
            fill
        })
        .press(if enabled { t.press } else { fill })
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
        .child(text(label).font(type_::LABEL).color(text_color).truncate());
    disabled::apply(el, !enabled)
}

pub(crate) fn update_choice(
    key: &str,
    label: &str,
    selected: bool,
    next: AppSettingsSnapshot,
) -> El {
    choice_button(
        key,
        label,
        selected,
        UiAction::UpdateSettingsDraft(Box::new(next)),
    )
}

pub(crate) fn update_button_enabled(
    key: &str,
    label: &str,
    next: AppSettingsSnapshot,
    enabled: bool,
) -> El {
    choice_button_enabled(
        key,
        label,
        false,
        UiAction::UpdateSettingsDraft(Box::new(next)),
        enabled,
    )
}

pub(crate) fn primary_button(key: &str, label: &str, action: UiAction) -> El {
    primary_button_enabled(key, label, action, true)
}

pub(crate) fn primary_button_enabled(
    key: &str,
    label: &str,
    action: UiAction,
    enabled: bool,
) -> El {
    let accent = theme::current_accent(4);
    let fill = if enabled { accent } else { disabled::fill() };
    let border = if enabled { accent } else { disabled::border() };
    let text_color = if enabled {
        Color::WHITE
    } else {
        disabled::text()
    };
    let el = el()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .px(space(tok::space::S6))
        .py(space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(fill)
        .border(1.0, border)
        .hover(fill)
        .press(fill)
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
        .child(text(label.to_owned()).font(type_::LABEL).color(text_color));
    disabled::apply(el, !enabled)
}

pub(crate) fn secondary_button(key: &str, label: &str, action: UiAction) -> El {
    secondary_button_enabled(key, label, action, true)
}

pub(crate) fn secondary_button_enabled(
    key: &str,
    label: &str,
    action: UiAction,
    enabled: bool,
) -> El {
    let t = theme::current_theme();
    let fill = if enabled {
        t.control_track
    } else {
        disabled::fill()
    };
    let border = if enabled {
        t.card_border
    } else {
        disabled::border()
    };
    let text_color = if enabled { t.text } else { disabled::text() };
    let el = el()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .px(space(tok::space::S3))
        .py(space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(fill)
        .border(1.0, border)
        .hover(if enabled { t.hover } else { fill })
        .press(if enabled { t.press } else { fill })
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
        .child(text(label.to_owned()).font(type_::LABEL).color(text_color));
    disabled::apply(el, !enabled)
}

pub(crate) fn toggle_control(key: &str, label: &str, on: bool, next: AppSettingsSnapshot) -> El {
    toggle_control_action(
        key,
        label,
        on,
        UiAction::UpdateSettingsDraft(Box::new(next)),
    )
}

pub(crate) fn toggle_control_action(key: &str, label: &str, on: bool, action: UiAction) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    el().key(key.to_owned())
        .role("switch")
        .label(format!("{label}: {}", if on { "On" } else { "Off" }))
        .checked(on)
        .focusable(true)
        .px(space(tok::space::S2))
        .py(space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(if on {
            accent.alpha(0.22)
        } else {
            t.control_off
        })
        .border(1.0, if on { accent } else { t.card_border })
        .hover(t.hover)
        .press(t.press)
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
        .child(
            text(if on { "On" } else { "Off" })
                .font(type_::LABEL)
                .color(if on { accent } else { t.text_secondary }),
        )
}

pub(crate) fn value_text(key: &str, value: String) -> El {
    text(value)
        .key(key.to_owned())
        .font(type_::MONO_CAPTION.mono())
        .color(theme::current_theme().text)
}
