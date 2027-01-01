//! Sanitized rich-text message rendering inside the chat stream.

use super::super::super::theme;
use emumble_core::{RichTextBlock, RichTextStyle, SanitizedTextMessage};
use emumble_mumble::{AutolinkPart, autolink_text};
use rune::tok::{self, type_};
use rune::{El, col, row, text};

use super::super::super::AppState;
use super::images;

pub(super) fn render_message(s: &AppState, msg: &SanitizedTextMessage, idx: usize) -> El {
    let t = theme::current_theme();
    let own_session = s
        .server_snapshot
        .as_ref()
        .map(|snapshot| snapshot.own_session);
    let sender = match msg.actor_session {
        Some(session) => s
            .users
            .get(&session)
            .map(|u| u.name.clone())
            .unwrap_or_else(|| {
                if Some(session) == own_session {
                    "You".to_owned()
                } else {
                    "Server".to_owned()
                }
            }),
        None => "Server".to_owned(),
    };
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
                .color(t.text_secondary)
                .selectable(true),
        );
    for (block_idx, block) in msg.spans.iter().enumerate() {
        body = body.child(render_block(block, idx, block_idx));
    }
    for (img_idx, src) in emumble_mumble::extract_image_sources(&msg.html)
        .iter()
        .enumerate()
    {
        if let Some(image) = images::render_image(idx, img_idx, &sender, src) {
            body = body.child(image);
        }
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
                .color(t.text_secondary)
                .selectable(true),
        );
    }
    for (span_idx, span) in block.spans.iter().enumerate() {
        let key = format!("chat-span-{msg_idx}-{block_idx}-{span_idx}");
        if let Some(href) = span.link_href.clone() {
            line_el = line_el.child(render_link(key, span.text.clone(), href));
            continue;
        }
        let parts = if span.style.code {
            vec![AutolinkPart {
                text: span.text.clone(),
                href: None,
            }]
        } else {
            autolink_text(&span.text)
        };
        if parts.is_empty() {
            line_el = line_el.child(render_plain(key, String::new(), span.style, &t));
            continue;
        }
        for (part_idx, part) in parts.into_iter().enumerate() {
            let part_key = if part_idx == 0 {
                key.clone()
            } else {
                format!("{key}-link-{part_idx}")
            };
            line_el = line_el.child(match part.href {
                Some(href) => render_link(part_key, part.text, href),
                None => render_plain(part_key, part.text, span.style, &t),
            });
        }
    }
    line_el
}

fn render_link(key: String, content: String, href: String) -> El {
    text(content)
        .key(key)
        .role("link")
        .font(type_::LABEL)
        .color(theme::current_accent(0))
        .selectable(true)
        .on_press(move |_s: &mut AppState, tx: &mut rune::Tx| {
            let _ = tx.open_url(&href);
        })
}

fn render_plain(key: String, content: String, style: RichTextStyle, t: &rune::tok::Theme) -> El {
    let mut text_el = text(content)
        .key(key)
        .font(span_font(style))
        .color(if style.code {
            theme::current_accent(3)
        } else {
            t.text
        })
        .selectable(true);
    if style.underline {
        text_el = text_el.color(theme::current_accent(0));
    }
    text_el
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
