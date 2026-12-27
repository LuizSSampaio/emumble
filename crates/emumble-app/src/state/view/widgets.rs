//! Shared small builders for the Rune shell views.

use super::super::theme;
use rune::tok::{self, type_};
use rune::{Color, El, col, el, row, text};

use crate::state::{AppState, UiAction};

pub(super) fn button(key: &str, label: impl Into<String>, action: UiAction) -> El {
    el().key(key.to_owned())
        .px(theme::current_space(tok::space::S3))
        .py(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(theme::current_theme().control_track)
        .border(1.0, theme::current_theme().card_border)
        .child(
            text(label.into())
                .font(type_::LABEL)
                .color(theme::current_theme().text),
        )
        .on_press(move |s: &mut AppState| {
            s.dispatch(action.clone());
        })
}

pub(super) fn badge(key: &str, label: impl Into<String>, color: Color, fill: Color) -> El {
    row()
        .key(key.to_owned())
        .px(theme::current_space(tok::space::S2))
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

pub(super) fn modal_shell(key: &str, title: &str, body: Vec<El>, close_action: UiAction) -> El {
    let t = theme::current_theme();
    let mut content = col()
        .key(key.to_owned())
        .w_full()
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
                .child(button(&format!("{key}-close"), "Close", close_action)),
        );
    for item in body {
        content = content.child(item);
    }
    content
}
