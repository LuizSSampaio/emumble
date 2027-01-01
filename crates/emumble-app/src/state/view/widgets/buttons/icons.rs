//! Icon button builders for the Rune shell views.

use rune::tok::{self, type_};
use rune::{Color, El, Icon, icon, text};

use super::super::disabled;
use super::{button_shell, label_color};
use crate::state::view::icons;
use crate::state::{UiAction, theme};

pub(crate) fn icon_button(
    key: &str,
    icon_key: &str,
    label: impl Into<String>,
    glyph: &'static Icon,
    icon_color: Color,
    action: UiAction,
) -> El {
    icon_button_enabled(key, icon_key, label, glyph, icon_color, action, true)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn icon_button_enabled(
    key: &str,
    icon_key: &str,
    label: impl Into<String>,
    glyph: &'static Icon,
    icon_color: Color,
    action: UiAction,
    enabled: bool,
) -> El {
    let label = label.into();
    let icon_color = if enabled {
        icon_color
    } else {
        disabled::color(icon_color)
    };
    let el = button_shell(key, action, enabled)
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
                .color(label_color(enabled))
                .truncate(),
        )
        .label(label);
    disabled::apply(el, !enabled)
}

pub(crate) fn icon_action_enabled(
    key: &str,
    icon_key: &str,
    glyph: &'static Icon,
    icon_color: Color,
    action: UiAction,
    enabled: bool,
) -> El {
    let el = icon_action_builder(key, icon_key, glyph, icon_color, action, enabled);
    disabled::apply(el, !enabled)
}

fn icon_action_builder(
    key: &str,
    icon_key: &str,
    glyph: &'static Icon,
    icon_color: Color,
    action: UiAction,
    enabled: bool,
) -> El {
    let icon_color = if enabled {
        icon_color
    } else {
        disabled::color(icon_color)
    };
    button_shell(key, action, enabled)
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
    icon_hover_button_enabled(key, icon_key, label, glyph, icon_color, action, true)
}

pub(crate) fn icon_hover_button_enabled(
    key: &str,
    icon_key: &str,
    label: impl Into<String>,
    glyph: &'static Icon,
    icon_color: Color,
    action: UiAction,
    enabled: bool,
) -> El {
    let label = label.into();
    let el = icon_action_builder(key, icon_key, glyph, icon_color, action, enabled)
        .label(label.clone())
        .help(label);
    disabled::apply(el, !enabled)
}

pub(crate) fn primary_icon_button(
    key: &str,
    icon_key: &str,
    label: impl Into<String>,
    glyph: &'static Icon,
    action: UiAction,
) -> El {
    primary_icon_button_enabled(key, icon_key, label, glyph, action, true)
}

pub(crate) fn primary_icon_button_enabled(
    key: &str,
    icon_key: &str,
    label: impl Into<String>,
    glyph: &'static Icon,
    action: UiAction,
    enabled: bool,
) -> El {
    let label = label.into();
    let accent = theme::current_accent(4);
    let fill = if enabled { accent } else { disabled::fill() };
    let border = if enabled { accent } else { disabled::border() };
    let fg = if enabled {
        Color::WHITE
    } else {
        disabled::text()
    };
    let el = button_shell(key, action, enabled)
        .role("button")
        .label(label.clone())
        .fill(fill)
        .border(1.0, border)
        .hover(fill)
        .press(fill)
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .child(
            icon(glyph, 14.0)
                .key(icon_key.to_owned())
                .color(fg)
                .shrink_by(0.0),
        )
        .child(text(label).font(type_::LABEL).color(fg).truncate());
    disabled::apply(el, !enabled)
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
