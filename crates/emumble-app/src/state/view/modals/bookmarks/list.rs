//! Saved server list and editable Quick Connect popup body.

use super::super::super::super::theme;
use emumble_core::{ServerBookmark, ServerEndpointKey, ServerId};
use rune::tok::{self, type_};
use rune::{El, ScrollSpec, col, row, text};

use super::super::super::super::{AppState, UiAction};
use super::super::super::icons;
use super::super::super::widgets::{
    button, input_row, line, popup_shell, primary_icon_button, text_field,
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
    for bookmark in &s.bookmarks {
        bookmarks = bookmarks.child(render_bookmark(s, bookmark));
    }
    body.push(bookmarks);
    body.push(
        row()
            .key("bookmarks-actions")
            .gap(theme::current_space(tok::space::S1))
            .child(button(
                "bookmark-add-button",
                "Add Bookmark",
                UiAction::OpenBookmarkEditor(None),
            ))
            .child(button(
                "bookmarks-ping-all",
                "Ping All",
                UiAction::PingAllBookmarks,
            )),
    );
    body.push(render_quick_connect(s));
    Some(popup_shell(
        "bookmarks-modal",
        "Server Bookmarks & Quick Connect",
        body,
        UiAction::CloseBookmarks,
        "connect-bookmarks-button",
    ))
}

fn render_bookmark(s: &AppState, bookmark: &ServerBookmark) -> El {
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

    let mut card = col()
        .key(format!("bookmark-row-{id}"))
        .w_full()
        .gap(2.0)
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(t.card)
        .border(1.0, t.card_border)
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
            .gap(theme::current_space(tok::space::S1))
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
            .child(button(
                &format!("bookmark-up-{id}"),
                "Up",
                UiAction::MoveBookmark {
                    id: id.clone(),
                    offset: -1,
                },
            ))
            .child(button(
                &format!("bookmark-down-{id}"),
                "Down",
                UiAction::MoveBookmark { id, offset: 1 },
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
    row()
        .key(format!("bookmark-credential-{bookmark_id}-{index}"))
        .w_full()
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .padding(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .child(
            text(format!("{username} · {password_note}"))
                .grow(1.0)
                .font(type_::LABEL)
                .color(t.text),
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
        ))
}

fn render_quick_connect(s: &AppState) -> El {
    let t = theme::current_theme();
    let form = &s.quick_connect;
    let host = text_field(
        "quick-connect-host",
        &form.host_buf.edit,
        "Server address",
        "voice.example.com or IP",
        false,
    )
    .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
        Some(&mut s.quick_connect.host_buf.edit)
    }))
    .on_input_change(|s: &mut AppState, _| s.quick_connect.sync_host())
    .on_submit(|s: &mut AppState, _| {
        s.dispatch(UiAction::ConnectQuick);
    });
    let port = text_field(
        "quick-connect-port",
        &form.port_buf.edit,
        "Port",
        "64738",
        false,
    )
    .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
        Some(&mut s.quick_connect.port_buf.edit)
    }))
    .on_input_change(|s: &mut AppState, _| s.quick_connect.sync_port())
    .on_submit(|s: &mut AppState, _| {
        s.dispatch(UiAction::ConnectQuick);
    });
    let username = text_field(
        "quick-connect-username",
        &form.username_buf.edit,
        "Username",
        "alice",
        false,
    )
    .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
        Some(&mut s.quick_connect.username_buf.edit)
    }))
    .on_input_change(|s: &mut AppState, _| s.quick_connect.sync_username())
    .on_submit(|s: &mut AppState, _| {
        s.dispatch(UiAction::ConnectQuick);
    });
    let password = text_field(
        "quick-connect-password",
        &form.password_buf.edit,
        "Password",
        "Optional server password",
        false,
    )
    .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
        Some(&mut s.quick_connect.password_buf.edit)
    }))
    .on_input_change(|s: &mut AppState, _| s.quick_connect.sync_password())
    .on_submit(|s: &mut AppState, _| {
        s.dispatch(UiAction::ConnectQuick);
    });

    let mut quick = col()
        .key("quick-connect-form")
        .w_full()
        .gap(4.0)
        .padding(theme::current_space(tok::space::S3))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .child(text("Quick Connect").font(type_::SECTION).color(t.text))
        .child(input_row("quick-connect-host", "Server Address / IP", host))
        .child(input_row("quick-connect-port", "Port", port))
        .child(input_row("quick-connect-username", "Username", username))
        .child(input_row("quick-connect-password", "Password", password));
    if let Some(err) = &form.error {
        quick = quick.child(line("quick-connect-error", err.clone(), false));
    }
    quick.child(primary_icon_button(
        "quick-connect-button",
        "quick-connect-button-icon",
        "Connect",
        &icons::CONNECT,
        UiAction::ConnectQuick,
    ))
}
