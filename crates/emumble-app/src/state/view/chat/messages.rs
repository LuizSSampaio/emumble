//! Sanitized rich-text message rendering inside the chat stream.

use super::super::super::theme;
use emumble_core::{RichTextBlock, RichTextStyle, SanitizedTextMessage};
use rune::tok::{self, type_};
use rune::{El, col, row, text};

use super::super::super::AppState;

pub(super) fn render_message(s: &AppState, msg: &SanitizedTextMessage, idx: usize) -> El {
    let t = theme::current_theme();
    let sender = msg
        .actor_session
        .and_then(|session| s.users.get(&session).map(|u| u.name.clone()))
        .unwrap_or_else(|| "Server".to_owned());
    let mut body = col()
        .key(format!("chat-message-{idx}"))
        .w_full()
        .gap(2.0)
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .child(
            text(format!("{sender}  (message {idx})"))
                .key(format!("chat-message-sender-{idx}"))
                .font(type_::MONO_CAPTION.mono())
                .color(t.text_secondary),
        );
    for (block_idx, block) in msg.spans.iter().enumerate() {
        body = body.child(render_block(block, idx, block_idx));
    }
    body
}

fn render_block(block: &RichTextBlock, msg_idx: usize, block_idx: usize) -> El {
    let t = theme::current_theme();
    let mut line_el = row()
        .key(format!("chat-block-{msg_idx}-{block_idx}"))
        .w_full()
        .gap(2.0)
        .items_start();
    if block.spans.is_empty() {
        return line_el.child(
            text(" ")
                .key(format!("chat-block-text-{msg_idx}-{block_idx}"))
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }
    for (span_idx, span) in block.spans.iter().enumerate() {
        let key = format!("chat-span-{msg_idx}-{block_idx}-{span_idx}");
        if let Some(url) = span.link_href.clone() {
            let href = url.clone();
            line_el = line_el.child(
                text(span.text.clone())
                    .key(key)
                    .font(type_::LABEL)
                    .color(theme::current_accent(0))
                    .on_press(move |_s: &mut AppState, tx: &mut rune::Tx| {
                        let _ = tx.open_url(&href);
                    }),
            );
        } else {
            let style = span.style;
            let mut text_el = text(span.text.clone())
                .key(key)
                .font(span_font(style))
                .color(if style.code {
                    theme::current_accent(3)
                } else {
                    t.text
                });
            if style.underline {
                text_el = text_el.color(theme::current_accent(0));
            }
            line_el = line_el.child(text_el);
        }
    }
    line_el
}

fn span_font(style: RichTextStyle) -> rune::TextStyle {
    if style.code {
        type_::MONO_CAPTION.mono()
    } else if style.bold && style.italic {
        rune::TextStyle::new(13.0, 700.0).italic()
    } else if style.bold {
        rune::TextStyle::new(13.0, 700.0)
    } else if style.italic {
        type_::BODY.italic()
    } else {
        type_::BODY
    }
}
