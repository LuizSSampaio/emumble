//! Saved server list and editable Quick Connect popup body.

use super::super::super::super::theme;
use emumble_core::{ServerBookmark, ServerEndpointKey, ServerId};
use rune::tok::{self, type_};
use rune::{El, ScrollSpec, col, row, text};

#[path = "quick_connect.rs"]
mod quick_connect;

use super::super::super::super::{AppState, UiAction};
use super::super::super::icons;
use super::super::super::widgets::{
    button, button_enabled, line, popup_shell, primary_icon_button,
};

pub(super) fn render(s: &AppState) -> Option<El> {
    let mut body = Vec::new();
    let mut bookmarks = col()
        .key("bookmarks-list")
        .w_full()
        .gap(4.0)
        .max_h(230.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if s.bookmarks.is_empty() {
        bookmarks = bookmarks.child(line(
            "bookmarks-empty",
            "No saved servers yet. Add a bookmark or use Quick Connect.",
            true,
        ));
    }
    let count = s.bookmarks.len();
    for (index, bookmark) in s.bookmarks.iter().enumerate() {
        bookmarks = bookmarks.child(render_bookmark(s, bookmark, index, count));
    }
    body.push(bookmarks);
    body.push(
        row()
            .key("bookmarks-actions")
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .flex_wrap()
            .child(button(
                "bookmark-add-button",
                "Add Bookmark",
                UiAction::OpenBookmarkEditor(None),
            ))
            .child(button_enabled(
                "bookmarks-ping-all",
                "Ping All",
                UiAction::PingAllBookmarks,
                !s.bookmarks.is_empty(),
            )),
    );
    body.push(quick_connect::render(s));
    Some(popup_shell(
        "bookmarks-modal",
        "Server Bookmarks & Quick Connect",
        body,
        UiAction::CloseBookmarks,
        "connect-bookmarks-button",
    ))
}

fn render_bookmark(s: &AppState, bookmark: &ServerBookmark, index: usize, count: usize) -> El {
    let t = theme::current_theme();
    let id = bookmark.id.clone();
    let endpoint = ServerEndpointKey::new(&bookmark.host, bookmark.port).ok();
    let ping = endpoint
        .as_ref()
        .and_then(|ep| s.ping_results.get(ep))
        .map(|p| {
            format!(
                "Online {}/{} | v{} | {} ms",
                p.users, p.max_users, p.version, p.rtt_ms
            )
        })
        .unwrap_or_else(|| "Offline / not probed".to_owned());

    let mut card = super::super::super::context_menu::attach(
        col()
            .key(format!("bookmark-row-{id}"))
            .w_full()
            .min_w(0.0)
            .gap(2.0)
            .padding(theme::current_space(tok::space::S2))
            .radius(tok::radius::SM)
            .clip_rounded(tok::radius::SM)
            .fill(t.card)
            .border(1.0, t.card_border),
        super::super::super::super::ContextTarget::Bookmark(id.clone()),
    )
    .child(line(
        &format!("bookmark-label-{id}"),
        format!(
            "{} — {}:{}",
            if bookmark.label.is_empty() {
                &bookmark.host
            } else {
                &bookmark.label
            },
            bookmark.host,
            bookmark.port,
        ),
        false,
    ))
    .child(line(&format!("bookmark-ping-{id}"), ping, true));

    let mut credentials = col()
        .key(format!("bookmark-credentials-{id}"))
        .w_full()
        .gap(2.0);
    credentials = credentials.child(render_credential(
        &id,
        0,
        &bookmark.username,
        bookmark.password.as_deref(),
    ));
    for (idx, credential) in bookmark.saved_credentials.iter().enumerate() {
        credentials = credentials.child(render_credential(
            &id,
            idx + 1,
            &credential.username,
            credential.password.as_deref(),
        ));
    }
    card = card.child(credentials).child(
        row()
            .key(format!("bookmark-actions-{id}"))
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .flex_wrap()
            .child(button(
                &format!("bookmark-edit-{id}"),
                "Edit",
                UiAction::OpenBookmarkEditor(Some(id.clone())),
            ))
            .child(button(
                &format!("bookmark-ping-button-{id}"),
                "Ping",
                UiAction::PingBookmark(id.clone()),
            ))
            .child(button(
                &format!("bookmark-delete-{id}"),
                "Delete",
                UiAction::DeleteBookmark(id.clone()),
            ))
            .child(button_enabled(
                &format!("bookmark-up-{id}"),
                "Up",
                UiAction::MoveBookmark {
                    id: id.clone(),
                    offset: -1,
                },
                index > 0,
            ))
            .child(button_enabled(
                &format!("bookmark-down-{id}"),
                "Down",
                UiAction::MoveBookmark { id, offset: 1 },
                index + 1 < count,
            )),
    );
    card
}

fn render_credential(
    bookmark_id: &ServerId,
    index: usize,
    username: &str,
    password: Option<&str>,
) -> El {
    let t = theme::current_theme();
    let key = if index == 0 {
        format!("bookmark-connect-{bookmark_id}")
    } else {
        format!("bookmark-connect-{bookmark_id}-cred-{index}")
    };
    let password_note = if password.is_some_and(|value| !value.is_empty()) {
        "password saved"
    } else {
        "no password"
    };
    super::super::super::context_menu::attach(
        row()
            .key(format!("bookmark-credential-{bookmark_id}-{index}"))
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .items_center()
            .padding(theme::current_space(tok::space::S1))
            .radius(tok::radius::SM)
            .clip_rounded(tok::radius::SM)
            .fill(t.control_track)
            .child(
                text(format!("{username} · {password_note}"))
                    .grow(1.0)
                    .min_w(0.0)
                    .font(type_::LABEL)
                    .color(t.text)
                    .truncate(),
            )
            .child(primary_icon_button(
                &key,
                &format!("{key}-icon"),
                "Connect",
                &icons::CONNECT,
                UiAction::ConnectBookmarkCredential {
                    id: bookmark_id.clone(),
                    index,
                },
            )),
        super::super::super::super::ContextTarget::BookmarkCredential {
            id: bookmark_id.clone(),
            index,
        },
    )
}
