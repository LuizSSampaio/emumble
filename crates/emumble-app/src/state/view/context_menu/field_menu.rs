//! Shared context-menu builder for all `text_input` fields (Undo/Redo/Cut/Copy/Paste/Delete/Select All/Clear).

use rune::{El, PopupEntry, PopupItem, PopupMenu, Shortcut, TextEdit};

use super::super::super::{AppState, UiAction};

fn shortcut_opt(spec: &str) -> Option<Shortcut> {
    spec.parse().ok()
}

fn with_shortcut(item: PopupItem, spec: &str) -> PopupItem {
    match shortcut_opt(spec) {
        Some(shortcut) => item.key_equivalent(shortcut),
        None => item,
    }
}

fn is_standard_edit_id(id: &str) -> bool {
    matches!(id, "cut" | "copy" | "paste" | "select-all")
}

fn push_entry(mut menu: PopupMenu, entry: PopupEntry) -> PopupMenu {
    match entry {
        PopupEntry::Item(item) => menu = menu.item(item),
        PopupEntry::Separator => menu = menu.separator(),
        PopupEntry::Submenu {
            title,
            menu: sub,
            enabled,
        } => menu = menu.submenu_enabled(title, sub, enabled),
        _ => {}
    }
    menu
}

fn rebuild_field_menu(
    incoming: PopupMenu,
    secure: bool,
    undo_len: usize,
    redo_len: usize,
    has_selection: bool,
    non_empty: bool,
    composer_can_send: Option<bool>,
) -> PopupMenu {
    let mut leading = Vec::new();
    let mut trailing = Vec::new();
    let mut saw_edit = false;
    let mut cut_enabled = false;
    let mut copy_enabled = false;
    let mut paste_enabled = true;

    for entry in incoming.entries().iter().cloned() {
        match &entry {
            PopupEntry::Item(item) if is_standard_edit_id(item.id()) => {
                saw_edit = true;
                match item.id() {
                    "cut" => cut_enabled = item.is_enabled(),
                    "copy" => copy_enabled = item.is_enabled(),
                    "paste" => paste_enabled = item.is_enabled(),
                    _ => {}
                }
            }
            _ if !saw_edit => leading.push(entry),
            _ => trailing.push(entry),
        }
    }
    while matches!(leading.last(), Some(PopupEntry::Separator)) {
        leading.pop();
    }
    while matches!(trailing.first(), Some(PopupEntry::Separator)) {
        trailing.remove(0);
    }

    let mut menu = PopupMenu::new();
    for entry in leading {
        menu = push_entry(menu, entry);
    }
    if !menu.entries().is_empty() {
        menu = menu.separator();
    }
    if !secure {
        menu = menu
            .item(with_shortcut(
                PopupItem::new("undo", "Undo").enabled(undo_len > 0),
                "mod+z",
            ))
            .item(with_shortcut(
                PopupItem::new("redo", "Redo").enabled(redo_len > 0),
                "mod+shift+z",
            ))
            .separator();
    }
    menu = menu
        .item(with_shortcut(
            PopupItem::new("cut", "Cut").enabled(cut_enabled),
            "mod+x",
        ))
        .item(with_shortcut(
            PopupItem::new("copy", "Copy").enabled(copy_enabled),
            "mod+c",
        ))
        .item(with_shortcut(
            PopupItem::new("paste", "Paste").enabled(paste_enabled),
            "mod+v",
        ))
        .item(PopupItem::new("delete", "Delete").enabled(has_selection))
        .separator()
        .item(with_shortcut(
            PopupItem::new("select-all", "Select All").enabled(non_empty),
            "mod+a",
        ))
        .item(PopupItem::new("clear", "Clear").enabled(non_empty));

    if !trailing.is_empty() {
        menu = menu.separator();
        for entry in trailing {
            menu = push_entry(menu, entry);
        }
    }
    if let Some(can_send) = composer_can_send {
        menu = menu
            .separator()
            .item(PopupItem::new("send-message", "Send Message").enabled(can_send));
    }
    menu
}

/// Attaches the standard edit context menu to any `text_input` backed by `TextEdit`.
pub(in crate::state::view) fn attach_text_edit_menu(
    input: El,
    access: impl Fn(&mut AppState) -> Option<&mut TextEdit> + Clone + 'static,
    after_change: impl Fn(&mut AppState) + Clone + 'static,
) -> El {
    attach_inner(input, access, after_change, false)
}

/// Attaches the standard edit context menu plus **Send Message** to the chat composer.
pub(in crate::state::view) fn attach_composer_menu(input: El) -> El {
    attach_inner(
        input,
        |s: &mut AppState| Some(s.chat.composer_edit_mut()),
        |s: &mut AppState| {
            s.chat.sync_composer_from_edit();
        },
        true,
    )
}

fn attach_inner(
    input: El,
    access: impl Fn(&mut AppState) -> Option<&mut TextEdit> + Clone + 'static,
    after_change: impl Fn(&mut AppState) + Clone + 'static,
    is_composer: bool,
) -> El {
    let access_for_build = access.clone();
    input.field_menu(
        move |s: &mut AppState, _ctx, incoming| {
            let composer_can_send = is_composer.then(|| !s.chat.composer.trim().is_empty());
            let Some(edit) = access_for_build(s) else {
                return incoming;
            };
            let secure = edit.is_secure();
            let (undo_len, redo_len) = edit.history_len();
            let has_selection = edit.has_any_selection();
            let non_empty = !edit.text.is_empty();
            rebuild_field_menu(
                incoming,
                secure,
                undo_len,
                redo_len,
                has_selection,
                non_empty,
                composer_can_send,
            )
        },
        move |s: &mut AppState, id, _ctx, _tx| match id {
            "undo" => {
                if let Some(edit) = access(s)
                    && !edit.is_secure()
                {
                    edit.undo();
                    after_change(s);
                }
            }
            "redo" => {
                if let Some(edit) = access(s)
                    && !edit.is_secure()
                {
                    edit.redo();
                    after_change(s);
                }
            }
            "delete" => {
                if let Some(edit) = access(s) {
                    let (a, b) = edit.range();
                    if a < b {
                        edit.paste("");
                        after_change(s);
                    }
                }
            }
            "clear" => {
                if let Some(edit) = access(s)
                    && !edit.text.is_empty()
                {
                    let len = edit.text.len();
                    edit.set_selection(0, len);
                    edit.paste("");
                    after_change(s);
                }
            }
            "send-message" if is_composer => {
                s.dispatch(UiAction::SendChat);
            }
            _ => {}
        },
    )
}
