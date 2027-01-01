//! Button builders for the Rune shell views.

use rune::tok::{self, type_};
use rune::{Color, El, Icon, el, icon, text};

use crate::state::view::icons;
use crate::state::{AppState, UiAction, theme};

fn button_shell(key: &str, action: UiAction) -> El {
    let t = theme::current_theme();
    el().key(key.to_owned())
        .min_w(0.0)
        .px(theme::current_space(tok::space::S3))
        .py(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .clip_rounded(tok::radius::SM)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
}

pub(crate) fn button(key: &str, label: impl Into<String>, action: UiAction) -> El {
    button_shell(key, action).child(
        text(label.into())
            .font(type_::LABEL)
            .color(theme::current_theme().text)
            .truncate(),
    )
}

pub(crate) fn choice_button(
    key: &str,
    label: impl Into<String>,
    selected: bool,
    action: UiAction,
) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let label = label.into();
    el().key(key.to_owned())
        .role("button")
        .label(label.clone())
        .min_w(0.0)
        .px(theme::current_space(tok::space::S3))
        .py(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .clip_rounded(tok::radius::SM)
        .fill(if selected { accent } else { t.control_track })
        .border(1.0, if selected { accent } else { t.card_border })
        .hover(if selected { accent } else { t.hover })
        .press(t.press)
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
        .child(
            text(label)
                .font(type_::LABEL)
                .color(if selected { Color::WHITE } else { t.text })
                .truncate(),
        )
}

pub(crate) fn primary_button(key: &str, label: impl Into<String>, action: UiAction) -> El {
    let accent = theme::current_accent(4);
    let label = label.into();
    el().key(key.to_owned())
        .role("button")
        .label(label.clone())
        .min_w(0.0)
        .px(theme::current_space(tok::space::S3))
        .py(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .clip_rounded(tok::radius::SM)
        .fill(accent)
        .border(1.0, accent)
        .hover(accent)
        .press(accent)
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
        .child(
            text(label)
                .font(type_::LABEL)
                .color(Color::WHITE)
                .truncate(),
        )
}

pub(crate) fn icon_button(
    key: &str,
    icon_key: &str,
    label: impl Into<String>,
    glyph: &'static Icon,
    icon_color: Color,
    action: UiAction,
) -> El {
    let label = label.into();
    button_shell(key, action)
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .child(
            icon(glyph, 14.0)
                .key(icon_key.to_owned())
                .color(icon_color)
                .shrink_by(0.0),
        )
        .child(
            text(label.clone())
                .font(type_::LABEL)
                .color(theme::current_theme().text)
                .truncate(),
        )
        .label(label)
}

pub(crate) fn icon_action(
    key: &str,
    icon_key: &str,
    glyph: &'static Icon,
    icon_color: Color,
    action: UiAction,
) -> El {
    button_shell(key, action)
        .shrink_by(0.0)
        .items_center()
        .justify_center()
        .child(icon(glyph, 14.0).key(icon_key.to_owned()).color(icon_color))
}

pub(crate) fn icon_hover_button(
    key: &str,
    icon_key: &str,
    label: impl Into<String>,
    glyph: &'static Icon,
    icon_color: Color,
    action: UiAction,
) -> El {
    let label = label.into();
    icon_action(key, icon_key, glyph, icon_color, action)
        .label(label.clone())
        .help(label)
}

pub(crate) fn primary_icon_button(
    key: &str,
    icon_key: &str,
    label: impl Into<String>,
    glyph: &'static Icon,
    action: UiAction,
) -> El {
    let label = label.into();
    let accent = theme::current_accent(4);
    button_shell(key, action)
        .role("button")
        .label(label.clone())
        .fill(accent)
        .border(1.0, accent)
        .hover(accent)
        .press(accent)
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .child(
            icon(glyph, 14.0)
                .key(icon_key.to_owned())
                .color(Color::WHITE)
                .shrink_by(0.0),
        )
        .child(
            text(label)
                .font(type_::LABEL)
                .color(Color::WHITE)
                .truncate(),
        )
}

pub(crate) fn close_button(key: &str, action: UiAction) -> El {
    icon_button(
        key,
        &format!("{key}-icon"),
        "Close",
        &icons::CLOSE,
        theme::current_accent(2),
        action,
    )
}
