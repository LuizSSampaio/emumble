//! Selection, link, and inline-image context-menu attachments for chat messages.

use std::sync::Arc;

use emumble_core::SanitizedTextMessage;
use rune::{El, Image, ImageMenu, PopupEntry, PopupItem, PopupMenu, Tx};

use super::super::super::super::models::ImageViewerAction;
use super::super::super::super::{AppState, UiAction};

/// Joins a sanitized chat message's rich-text blocks into copyable plain text.
pub(in crate::state::view) fn message_plain_text(msg: &SanitizedTextMessage) -> String {
    msg.spans
        .iter()
        .map(|block| {
            block
                .spans
                .iter()
                .map(|span| span.text.as_str())
                .collect::<String>()
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn append_message_items(
    mut menu: PopupMenu,
    has_text: bool,
    actor_session: Option<u32>,
) -> PopupMenu {
    if !menu.entries().is_empty() {
        menu = menu.separator();
    }
    menu = menu
        .item(PopupItem::new("chat-copy-message", "Copy Message").enabled(has_text))
        .item(PopupItem::new("chat-quote-message", "Quote in Chat").enabled(has_text))
        .item(PopupItem::new("chat-select-all", "Select All Messages"))
        .item(PopupItem::new("chat-copy-sender", "Copy Username"));
    if actor_session.is_some() {
        menu = menu.item(PopupItem::new(
            "chat-message-sender",
            "Send Private Message",
        ));
    }
    menu
}

fn handle_message_pick(
    s: &mut AppState,
    id: &str,
    sender: &str,
    actor_session: Option<u32>,
    plain_text: &str,
    tx: &mut Tx,
) {
    match id {
        "chat-copy-message" => tx.copy(plain_text.to_owned()),
        "chat-quote-message" => {
            s.dispatch(UiAction::QuoteChatMessage {
                sender: sender.to_owned(),
                text: plain_text.to_owned(),
            });
        }
        "chat-select-all" => tx.select_all_text("chat-messages"),
        "chat-copy-sender" => tx.copy(sender.to_owned()),
        "chat-message-sender" => {
            if let Some(session) = actor_session {
                s.dispatch(UiAction::OpenPrivateChat(session));
            }
        }
        _ => {}
    }
}

/// Extends Rune's built-in selection menu on a chat message body wrapper.
pub(in crate::state::view) fn attach_message_selection_menu(
    el: El,
    sender: String,
    actor_session: Option<u32>,
    plain_text: String,
) -> El {
    let has_text = !plain_text.is_empty();
    el.selection_menu(
        move |_s: &AppState, _ctx, menu| append_message_items(menu, has_text, actor_session),
        move |s: &mut AppState, id, _ctx, tx| {
            handle_message_pick(s, id, &sender, actor_session, &plain_text, tx);
        },
    )
}

/// Extends Rune's built-in selection menu on a chat hyperlink leaf with Open/Copy Link.
pub(in crate::state::view) fn attach_link_selection_menu(
    el: El,
    href: String,
    sender: String,
    actor_session: Option<u32>,
    plain_text: String,
) -> El {
    let has_text = !plain_text.is_empty();
    el.selection_menu(
        move |_s: &AppState, _ctx, incoming| {
            let mut menu = PopupMenu::new()
                .item(PopupItem::new("chat-open-link", "Open Link"))
                .item(PopupItem::new("chat-copy-link", "Copy Link Address"));
            if !incoming.entries().is_empty() {
                menu = menu.separator();
                for entry in incoming.entries().iter().cloned() {
                    if let PopupEntry::Item(item) = entry {
                        menu = menu.item(item);
                    }
                }
            }
            append_message_items(menu, has_text, actor_session)
        },
        move |s: &mut AppState, id, _ctx, tx| match id {
            "chat-open-link" => {
                let _ = tx.open_url(&href);
            }
            "chat-copy-link" => tx.copy(href.clone()),
            other => handle_message_pick(s, other, &sender, actor_session, &plain_text, tx),
        },
    )
}

/// Attaches Rune's image menu (Save Image As…, Copy Image) plus Open in Viewer to an inline image.
pub(in crate::state::view) fn attach_inline_image_menu(
    el: El,
    image: &Image,
    bytes: Arc<[u8]>,
    src: String,
    sender: Option<String>,
    return_focus_key: String,
) -> El {
    el.image_menu(ImageMenu::new(image).save_bytes(bytes))
        .selection_menu(
            |_s: &AppState, _ctx, incoming| {
                let mut menu =
                    PopupMenu::new().item(PopupItem::new("open-image-viewer", "Open in Viewer"));
                if !incoming.entries().is_empty() {
                    menu = menu.separator();
                    for entry in incoming.entries().iter().cloned() {
                        if let PopupEntry::Item(item) = entry {
                            menu = menu.item(item);
                        }
                    }
                }
                menu
            },
            move |s: &mut AppState, id, _ctx, _tx| {
                if id == "open-image-viewer" {
                    s.dispatch(UiAction::ImageViewer(ImageViewerAction::Open {
                        src: src.clone(),
                        sender: sender.clone(),
                        return_focus_key: return_focus_key.clone(),
                    }));
                }
            },
        )
}
