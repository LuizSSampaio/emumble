//! Context menus for bookmarks, saved credentials, and color schemes.

use emumble_core::ServerId;

use super::super::super::{AppState, UiAction, theme};
use super::super::icons;
use super::{ContextMenuEntry, FloatingContextMenu};

mod security;

pub(super) use security::{populate_ban_entry, populate_identity, populate_tofu_cert};

pub(super) fn populate_bookmark(s: &AppState, id: &ServerId, menu: &mut FloatingContextMenu) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    let Some(bookmark) = s.bookmarks.iter().find(|b| &b.id == id) else {
        menu.push(ContextMenuEntry::secondary(
            "context-bookmark-missing",
            "Bookmark no longer present.",
        ));
        return;
    };
    let address = format!("{}:{}", bookmark.host, bookmark.port);
    let title = if bookmark.label.is_empty() {
        address.clone()
    } else {
        bookmark.label.clone()
    };
    menu.push(ContextMenuEntry::header("context-bookmark-title", title));
    menu.push(ContextMenuEntry::action(
        "context-bookmark-connect",
        "Connect",
        &icons::CONNECT,
        green,
        UiAction::ConnectBookmark(id.clone()),
    ));
    menu.push(ContextMenuEntry::action(
        "context-bookmark-ping",
        "Ping Server",
        &icons::REFRESH,
        blue,
        UiAction::PingBookmark(id.clone()),
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-bookmark-copy-address",
        "Copy Server Address",
        address,
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-bookmark-copy-username",
        "Copy Username",
        bookmark.username.clone(),
    ));
    menu.push(ContextMenuEntry::divider("context-bookmark-divider"));
    menu.push(ContextMenuEntry::action(
        "context-bookmark-edit",
        "Edit Bookmark",
        &icons::EDIT,
        blue,
        UiAction::OpenBookmarkEditor(Some(id.clone())),
    ));
    menu.push(ContextMenuEntry::action(
        "context-bookmark-up",
        "Move Up",
        &icons::ARROW_RIGHT,
        blue,
        UiAction::MoveBookmark {
            id: id.clone(),
            offset: -1,
        },
    ));
    menu.push(ContextMenuEntry::action(
        "context-bookmark-down",
        "Move Down",
        &icons::ARROW_RIGHT,
        blue,
        UiAction::MoveBookmark {
            id: id.clone(),
            offset: 1,
        },
    ));
    menu.push(ContextMenuEntry::action(
        "context-bookmark-delete",
        "Delete Bookmark",
        &icons::TRASH,
        red,
        UiAction::DeleteBookmark(id.clone()),
    ));
}

pub(super) fn populate_bookmark_credential(
    s: &AppState,
    id: &ServerId,
    index: usize,
    menu: &mut FloatingContextMenu,
) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let Some(bookmark) = s.bookmarks.iter().find(|b| &b.id == id) else {
        menu.push(ContextMenuEntry::secondary(
            "context-credential-missing",
            "Bookmark no longer present.",
        ));
        return;
    };
    let username = if index == 0 {
        bookmark.username.clone()
    } else {
        match bookmark.saved_credentials.get(index - 1) {
            Some(cred) => cred.username.clone(),
            None => {
                menu.push(ContextMenuEntry::secondary(
                    "context-credential-missing",
                    "Credential no longer present.",
                ));
                return;
            }
        }
    };
    let address = format!("{}:{}", bookmark.host, bookmark.port);
    menu.push(ContextMenuEntry::header(
        "context-credential-title",
        username.clone(),
    ));
    menu.push(ContextMenuEntry::action(
        "context-credential-connect",
        format!("Connect as {username}"),
        &icons::CONNECT,
        green,
        UiAction::ConnectBookmarkCredential {
            id: id.clone(),
            index,
        },
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-credential-copy-username",
        "Copy Username",
        username,
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-credential-copy-address",
        "Copy Server Address",
        address,
    ));
    menu.push(ContextMenuEntry::action(
        "context-credential-edit",
        "Edit Bookmark",
        &icons::EDIT,
        blue,
        UiAction::OpenBookmarkEditor(Some(id.clone())),
    ));
}

pub(super) fn populate_color_scheme(
    _s: &AppState,
    id: &str,
    builtin: bool,
    menu: &mut FloatingContextMenu,
) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    menu.push(ContextMenuEntry::header(
        "context-scheme-title",
        format!("Color Scheme: {id}"),
    ));
    menu.push(ContextMenuEntry::action(
        "context-scheme-select",
        "Select Color Scheme",
        &icons::CHECK,
        green,
        UiAction::SelectColorScheme(Some(id.to_owned())),
    ));
    if !builtin {
        menu.push(ContextMenuEntry::action(
            "context-scheme-edit",
            "Edit Color Scheme",
            &icons::EDIT,
            blue,
            UiAction::OpenColorSchemeEditor(id.to_owned()),
        ));
    }
    menu.push(ContextMenuEntry::copy_text(
        "context-scheme-copy-id",
        "Copy Scheme ID",
        id.to_owned(),
    ));
    if !builtin {
        menu.push(ContextMenuEntry::divider("context-scheme-divider"));
        menu.push(ContextMenuEntry::action(
            "context-scheme-delete",
            "Delete Color Scheme",
            &icons::TRASH,
            red,
            UiAction::DeleteColorScheme(id.to_owned()),
        ));
    }
}
