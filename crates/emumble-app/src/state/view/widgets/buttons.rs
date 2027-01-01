//! Button builders for the Rune shell views.

use rune::tok::{self, type_};
use rune::{Color, El, el, text};

use super::disabled;
use crate::state::{AppState, UiAction, theme};

fn button_shell(key: &str, action: UiAction, enabled: bool) -> El {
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
    el().key(key.to_owned())
        .px(theme::current_space(tok::space::S3))
        .py(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .clip_rounded(tok::radius::SM)
        .fill(fill)
        .border(1.0, border)
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
}

fn label_color(enabled: bool) -> Color {
    if enabled {
        theme::current_theme().text
    } else {
        disabled::text()
    }
}

pub(crate) fn button(key: &str, label: impl Into<String>, action: UiAction) -> El {
    button_enabled(key, label, action, true)
}

pub(crate) fn button_enabled(
    key: &str,
    label: impl Into<String>,
    action: UiAction,
    enabled: bool,
) -> El {
    let el = button_shell(key, action, enabled).child(
        text(label.into())
            .font(type_::LABEL)
            .color(label_color(enabled))
            .truncate(),
    );
    disabled::apply(el, !enabled)
}

pub(crate) fn choice_button(
    key: &str,
    label: impl Into<String>,
    selected: bool,
    action: UiAction,
) -> El {
    choice_button_enabled(key, label, selected, action, true)
}

fn choice_button_enabled(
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
        .px(theme::current_space(tok::space::S3))
        .py(theme::current_space(tok::space::S1))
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

pub(crate) fn primary_button_enabled(
    key: &str,
    label: impl Into<String>,
    action: UiAction,
    enabled: bool,
) -> El {
    let accent = theme::current_accent(4);
    let label = label.into();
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
        .label(label.clone())
        .px(theme::current_space(tok::space::S3))
        .py(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .clip_rounded(tok::radius::SM)
        .fill(fill)
        .border(1.0, border)
        .hover(fill)
        .press(fill)
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
        .child(text(label).font(type_::LABEL).color(text_color).truncate());
    disabled::apply(el, !enabled)
}

mod icons;
pub(crate) use icons::{
    close_button, icon_action_enabled, icon_button, icon_button_enabled, icon_hover_button,
    icon_hover_button_enabled, primary_icon_button, primary_icon_button_enabled,
};
