//! Server Bookmarks & Quick Connect modal and bookmark editor.

use super::super::super::theme;
use emumble_core::ServerEndpointKey;
use rune::tok::{self, type_};
use rune::{El, col, row, text};

use super::super::super::{AppState, UiAction};
use super::super::widgets::{button, line, modal_shell};

pub(super) fn render(s: &AppState) -> Option<El> {
    if !s.bookmarks_open && s.bookmark_editor.is_none() {
        return None;
    }
    let mut body = Vec::new();
    if !s.bookmarks_open && s.bookmark_editor.is_some() {
        return render_editor(s);
    }
    let mut bookmarks = col().key("bookmarks-list").w_full().gap(4.0);
    if s.bookmarks.is_empty() {
        bookmarks = bookmarks.child(line(
            "bookmarks-empty",
            "No saved servers yet. Add a bookmark or use Quick Connect.",
            true,
        ));
    }
    for bookmark in &s.bookmarks {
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
        bookmarks = bookmarks.child(
            row()
                .key(format!("bookmark-row-{id}"))
                .w_full()
                .gap(theme::current_space(tok::space::S1))
                .items_center()
                .padding(theme::current_space(tok::space::S2))
                .radius(tok::radius::SM)
                .fill(theme::current_theme().control_track)
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(line(
                            &format!("bookmark-label-{id}"),
                            format!(
                                "{} — {}:{} ({})",
                                if bookmark.label.is_empty() {
                                    &bookmark.host
                                } else {
                                    &bookmark.label
                                },
                                bookmark.host,
                                bookmark.port,
                                bookmark.username
                            ),
                            false,
                        ))
                        .child(line(&format!("bookmark-ping-{id}"), ping, true)),
                )
                .child(button(
                    &format!("bookmark-connect-{id}"),
                    "Connect",
                    UiAction::ConnectBookmark(id.clone()),
                ))
                .child(button(
                    &format!("bookmark-ping-button-{id}"),
                    "Ping",
                    UiAction::PingBookmark(id.clone()),
                ))
                .child(button(
                    &format!("bookmark-edit-{id}"),
                    "Edit",
                    UiAction::OpenBookmarkEditor(Some(id.clone())),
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
    let t = theme::current_theme();
    let form = &s.quick_connect;
    let quick = col()
        .key("quick-connect-form")
        .w_full()
        .gap(2.0)
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .child(text("Quick Connect").font(type_::SECTION).color(t.text))
        .child(line(
            "quick-connect-host",
            format!(
                "Host: {} | Port: {} | Username: {}",
                form.host, form.port, form.username
            ),
            false,
        ))
        .child(line(
            "quick-connect-password",
            format!(
                "Password: {}",
                if form.password.is_empty() {
                    "(none)".to_owned()
                } else {
                    "*".repeat(form.password.chars().count())
                }
            ),
            true,
        ));
    let quick = if let Some(err) = &form.error {
        quick.child(line("quick-connect-error", err.clone(), false))
    } else {
        quick
    };
    body.push(quick.child(button(
        "quick-connect-button",
        "Connect",
        UiAction::ConnectQuick,
    )));

    if let Some(editor_el) = render_editor(s) {
        let _ = body;
        return Some(editor_el);
    }
    Some(modal_shell(
        "bookmarks-modal",
        "Server Bookmarks & Quick Connect",
        body,
        UiAction::CloseBookmarks,
    ))
}

fn render_editor(s: &AppState) -> Option<El> {
    let editor = s.bookmark_editor.as_ref()?;
    let mut fields = col()
        .key("bookmark-editor-form")
        .w_full()
        .gap(2.0)
        .child(line(
            "bookmark-editor-label",
            format!("Label: {}", editor.label),
            false,
        ))
        .child(line(
            "bookmark-editor-host",
            format!("Host: {} | Port: {}", editor.host, editor.port),
            false,
        ))
        .child(line(
            "bookmark-editor-username",
            format!("Username: {}", editor.username),
            false,
        ))
        .child(line(
            "bookmark-editor-password",
            format!(
                "Password: {}",
                if editor.password.is_empty() {
                    "(none)".to_owned()
                } else {
                    "*".repeat(editor.password.chars().count())
                }
            ),
            true,
        ))
        .child(line(
            "bookmark-editor-auto-connect",
            format!("Auto-connect: {}", editor.auto_connect),
            true,
        ));
    if let Some(err) = &editor.error {
        fields = fields.child(line("bookmark-editor-error", err.clone(), false));
    }
    let body = vec![
        fields,
        row()
            .key("bookmark-editor-actions")
            .gap(theme::current_space(tok::space::S1))
            .child(button(
                "bookmark-editor-save",
                "Save Bookmark",
                UiAction::SaveBookmarkEditor,
            ))
            .child(button(
                "bookmark-editor-cancel",
                "Cancel",
                UiAction::CloseBookmarkEditor,
            )),
    ];
    Some(modal_shell(
        "bookmark-editor-modal",
        if editor.editing.is_some() {
            "Edit Bookmark"
        } else {
            "New Bookmark"
        },
        body,
        UiAction::CloseBookmarkEditor,
    ))
}
