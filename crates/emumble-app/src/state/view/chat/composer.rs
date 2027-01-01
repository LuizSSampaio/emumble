//! Chat composer with attachment toolbar, send action, and max-message-length warning.

use rune::tok::{self, type_};
use rune::{Align, Color, El, col, el, icon, row, text, text_input};

use super::super::super::models::message_length_status;
use super::super::super::theme;
use super::super::super::{AppState, UiAction};
use super::super::icons;
use super::super::widgets::disabled;
use super::composer_controls as controls;
use super::emoji;

pub(super) fn render_composer(s: &AppState) -> El {
    let t = theme::current_theme();
    let max_length = s
        .server_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.config.message_length);
    let (used, too_long) = message_length_status(&s.chat.composer, max_length);
    let composer = row()
        .key("chat-composer")
        .w_full()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .flex_wrap()
        .padding(theme::current_space(tok::space::S1))
        .radius(tok::radius::MD)
        .clip_rounded(tok::radius::MD)
        .fill(t.control_track)
        .border(
            1.0,
            if too_long {
                theme::current_accent(2)
            } else {
                t.card_border
            },
        )
        .child(controls::emoji_button(s.chat.emoji_picker_open))
        .child(controls::attach_image_button())
        .child(controls::attach_gif_button())
        .child(toolbar_divider())
        .child(super::super::context_menu::attach_composer_menu(
            text_input(s.chat.composer_edit(), type_::BODY)
                .key("chat-composer-text")
                .label("Message")
                .placeholder("Type a message...", t.text_secondary)
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .h(32.0)
                .px(theme::current_space(tok::space::S1))
                .align_y(Align::Center)
                .fill(Color::TRANSPARENT)
                .color(t.text)
                .focus_border(theme::current_accent(4))
                .on_edit(|s: &mut AppState| s.chat.composer_edit_mut())
                .on_input_change(|s: &mut AppState, _tx| {
                    s.chat.sync_composer_from_edit();
                })
                .on_input_paste(|s: &mut AppState, content, _tx| {
                    controls::handle_image_paste(s, content)
                })
                .on_submit(|s: &mut AppState, _tx| {
                    s.dispatch(UiAction::SendChat);
                }),
        ))
        .child(send_button(!s.chat.composer.trim().is_empty() && !too_long));

    let mut area = col()
        .key("chat-composer-area")
        .w_full()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S1));
    if s.chat.emoji_picker_open {
        area = area.child(emoji::render_picker());
    }
    area = area.child(composer);
    if too_long && let Some(limit) = max_length {
        area = area.child(
            text(format!("{used}/{limit} characters — over limit"))
                .key("chat-length-warning")
                .font(type_::LABEL)
                .color(theme::current_accent(2))
                .wrap_anywhere(),
        );
    }
    area
}

fn toolbar_divider() -> El {
    let t = theme::current_theme();
    el().key("chat-composer-divider")
        .w(1.0)
        .h(20.0)
        .fill(t.card_border)
}

fn send_button(enabled: bool) -> El {
    let accent = theme::current_accent(4);
    let fill = if enabled { accent } else { disabled::fill() };
    let border = if enabled { accent } else { disabled::border() };
    let icon_color = if enabled {
        Color::WHITE
    } else {
        disabled::text()
    };
    let el = el()
        .key("chat-send-button")
        .role("button")
        .label("Send")
        .help("Send")
        .focusable(true)
        .w(32.0)
        .h(32.0)
        .items_center()
        .justify_center()
        .radius(tok::radius::SM)
        .fill(fill)
        .border(1.0, border)
        .hover(fill)
        .press(fill)
        .on_press(|s: &mut AppState| {
            s.dispatch(UiAction::SendChat);
        })
        .child(
            icon(&icons::SEND, 15.0)
                .key("chat-send-button-icon")
                .color(icon_color),
        );
    disabled::apply(el, !enabled)
}
