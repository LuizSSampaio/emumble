//! Shared small builders for the Rune shell views.

use rune::tok::{self, type_};
use rune::{Color, El, TextEdit, Tx, col, el, row, text, text_input};

use crate::state::{AppState, UiAction};

pub(super) fn button(key: &str, label: impl Into<String>, action: UiAction) -> El {
    el().key(key.to_owned())
        .px(tok::space::S3)
        .py(tok::space::S1)
        .radius(tok::radius::SM)
        .fill(tok::theme(true).control_track)
        .border(1.0, tok::theme(true).card_border)
        .child(
            text(label.into())
                .font(type_::LABEL)
                .color(tok::theme(true).text),
        )
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
}

pub(super) fn badge(key: &str, label: impl Into<String>, color: Color, fill: Color) -> El {
    row()
        .key(key.to_owned())
        .px(tok::space::S2)
        .py(2.0)
        .radius(tok::radius::SM)
        .fill(fill)
        .border(1.0, color)
        .child(
            text(label.into())
                .font(type_::MONO_CAPTION.mono())
                .color(color),
        )
}

pub(super) fn card(key: &str, title: impl Into<String>, children: Vec<El>) -> El {
    let t = tok::theme(true);
    let mut card = col()
        .key(key.to_owned())
        .w_full()
        .padding(tok::space::S3)
        .gap(tok::space::S1)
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
    let t = tok::theme(true);
    text(label.into())
        .key(key.to_owned())
        .font(type_::LABEL)
        .color(if secondary { t.text_secondary } else { t.text })
        .wrap()
}

fn modal_content(key: &str, title: &str, body: Vec<El>, close_action: UiAction) -> El {
    let t = tok::theme(true);
    let mut content = col()
        .key(key.to_owned())
        .padding(tok::space::S6)
        .gap(tok::space::S2)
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
                .child(button(&format!("{key}-close"), "Close", close_action)),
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
    let t = tok::theme(true);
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
    el().key(format!("{key}-backdrop"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.48,
        })
        .child(dialog)
}

pub(super) fn text_field(
    key: &str,
    edit: &TextEdit,
    label: &str,
    placeholder: &str,
    invalid: bool,
) -> El {
    let t = tok::theme(true);
    let invalid_color = tok::accent(2, true);
    text_input(edit, type_::BODY)
        .key(key.to_owned())
        .label(label.to_owned())
        .placeholder(placeholder.to_owned(), t.text_secondary)
        .color(t.text)
        .single_line()
        .w_full()
        .h(32.0)
        .px(tok::space::S2)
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
            tok::accent(4, true)
        })
}

pub(super) fn input_row(key: &str, label: &str, field: El) -> El {
    let t = tok::theme(true);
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
