//! Shared small builders for the Rune shell views.

mod buttons;
pub(crate) mod disabled;

pub(super) use buttons::{
    button, button_enabled, choice_button, close_button, icon_action_enabled, icon_button,
    icon_button_enabled, icon_hover_button, icon_hover_button_enabled, primary_button_enabled,
    primary_icon_button, primary_icon_button_enabled,
};

use super::super::theme;
use rune::tok::{self, type_};
use rune::{Color, El, Icon, TextEdit, Tx, col, el, icon, row, text, text_input};

use crate::state::{AppState, UiAction};

fn badge_shell(key: &str, color: Color, fill: Color) -> El {
    row()
        .key(key.to_owned())
        .px(theme::current_space(tok::space::S2))
        .py(2.0)
        .radius(tok::radius::SM)
        .fill(fill)
        .border(1.0, color)
}

pub(super) fn badge(key: &str, label: impl Into<String>, color: Color, fill: Color) -> El {
    badge_shell(key, color, fill).child(
        text(label.into())
            .font(type_::MONO_CAPTION.mono())
            .color(color),
    )
}

pub(super) fn icon_badge(
    key: &str,
    label: impl Into<String>,
    glyph: &'static Icon,
    color: Color,
    fill: Color,
) -> El {
    badge_shell(key, color, fill)
        .gap(4.0)
        .items_center()
        .child(icon(glyph, 12.0).key(format!("{key}-icon")).color(color))
        .child(
            text(label.into())
                .font(type_::MONO_CAPTION.mono())
                .color(color),
        )
}

pub(super) fn card(key: &str, title: impl Into<String>, children: Vec<El>) -> El {
    let t = theme::current_theme();
    let mut card = col()
        .key(key.to_owned())
        .w_full()
        .padding(theme::current_space(tok::space::S3))
        .gap(theme::current_space(tok::space::S1))
        .radius(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            text(title.into())
                .font(type_::SECTION)
                .color(t.text_secondary),
        );
    for child in children {
        card = card.child(child);
    }
    card
}

pub(super) fn line(key: &str, label: impl Into<String>, secondary: bool) -> El {
    let t = theme::current_theme();
    text(label.into())
        .key(key.to_owned())
        .font(type_::LABEL)
        .color(if secondary { t.text_secondary } else { t.text })
        .wrap()
}

fn modal_content(key: &str, title: &str, body: Vec<El>, close_action: UiAction) -> El {
    let t = theme::current_theme();
    let mut content = col()
        .key(key.to_owned())
        .padding(theme::current_space(tok::space::S6))
        .gap(theme::current_space(tok::space::S2))
        .radius(tok::radius::LG)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text(title.to_owned())
                        .key(format!("{key}-title"))
                        .font(type_::TITLE)
                        .color(t.text),
                )
                .child(close_button(&format!("{key}-close"), close_action)),
        );
    for item in body {
        content = content.child(item);
    }
    content
}

pub(super) fn modal_shell(key: &str, title: &str, body: Vec<El>, close_action: UiAction) -> El {
    modal_content(key, title, body, close_action).w_full()
}

pub(super) fn popup_shell(
    key: &str,
    title: &str,
    body: Vec<El>,
    close_action: UiAction,
    focus_return: &str,
) -> El {
    let t = theme::current_theme();
    let close_for_modal = close_action.clone();
    let close_for_escape = close_action.clone();
    let dialog = modal_content(key, title, body, close_action)
        .role("dialog")
        .w(640.0)
        .max_h(670.0)
        .shadow(16.0, 32.0, t.shadow)
        .modal_tx(true, move |s: &mut AppState, _tx: &mut Tx| {
            s.dispatch(close_for_modal.clone());
        })
        .on_escape(move |s: &mut AppState, _tx: &mut Tx| {
            s.dispatch(close_for_escape.clone());
        })
        .focus_return(focus_return.to_owned());
    let scrim = if theme::current_dark() {
        Color::BLACK.alpha(0.62)
    } else {
        Color::BLACK.alpha(0.32)
    };
    el().key(format!("{key}-backdrop"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .fill(scrim)
        .child(dialog)
}

pub(super) fn text_field(
    key: &str,
    edit: &TextEdit,
    label: &str,
    placeholder: &str,
    invalid: bool,
) -> El {
    let t = theme::current_theme();
    let invalid_color = theme::current_accent(2);
    text_input(edit, type_::BODY)
        .key(key.to_owned())
        .label(label.to_owned())
        .placeholder(placeholder.to_owned(), t.text_secondary)
        .color(t.text)
        .single_line()
        .w_full()
        .h(32.0)
        .px(theme::current_space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(t.bg)
        .border(
            1.0,
            if invalid {
                invalid_color
            } else {
                t.card_border
            },
        )
        .focus_border(if invalid {
            invalid_color
        } else {
            theme::current_accent(4)
        })
}

pub(super) fn input_row(key: &str, label: &str, field: El) -> El {
    let t = theme::current_theme();
    col()
        .key(format!("{key}-row"))
        .w_full()
        .gap(2.0)
        .child(
            text(label.to_owned())
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(field)
}
