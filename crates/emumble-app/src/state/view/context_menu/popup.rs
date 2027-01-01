//! Themed in-window renderer for Rune `PopupMenuRequest` menus (fields, selection, links, images).

use rune::{Color, El, Icon, PopupEntry, PopupItem, PopupMenu, PopupMenuRequest, Tx};

use super::super::super::{AppState, theme};
use super::super::icons;
use super::{ContextMenuEntry, FloatingContextMenu};

pub(super) fn render(req: &PopupMenuRequest) -> El {
    let point = req.point();
    let mut menu = FloatingContextMenu::new("context-menu", "Context Menu", [point.x, point.y]);
    let open_path = req.submenu_open_path().borrow().clone();
    populate_entries(req, req.menu(), &[], &open_path, &mut menu);
    menu.into_el_tx(|s: &mut AppState, tx: &mut Tx| {
        if let Some(old) = s.popup_menu.take() {
            old.discard();
        }
        tx.resolve_popup_menu(None);
    })
}

fn populate_entries(
    req: &PopupMenuRequest,
    popup: &PopupMenu,
    prefix: &[usize],
    open_path: &[usize],
    out: &mut FloatingContextMenu,
) {
    let t = theme::current_theme();
    let div_prefix = if prefix.is_empty() {
        String::new()
    } else {
        prefix
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join("-")
            + "-"
    };
    for (idx, entry) in popup.entries().iter().enumerate() {
        match entry {
            PopupEntry::Item(item) => {
                let (glyph, color) = item_visual(item, t.text_secondary);
                let shortcut = item.key_equivalent_shortcut().map(format_shortcut);
                let id = item.id().to_owned();
                let enabled = item.is_enabled();
                out.push(ContextMenuEntry::item(
                    format!("popup-menu-item-{id}"),
                    item.title().to_owned(),
                    glyph,
                    color,
                    enabled,
                    item.is_checked(),
                    shortcut,
                    enabled.then_some(move |s: &mut AppState, tx: &mut Tx| {
                        if let Some(old) = s.popup_menu.take() {
                            old.discard();
                        }
                        tx.resolve_popup_menu(Some(&id));
                    }),
                ));
            }
            PopupEntry::Separator => {
                out.push(ContextMenuEntry::divider(format!(
                    "popup-menu-divider-{div_prefix}{idx}"
                )));
            }
            PopupEntry::Submenu {
                title,
                menu,
                enabled,
            } => {
                let mut path = prefix.to_vec();
                path.push(idx);
                let is_open = open_path.starts_with(&path);
                let toggle_path = path.clone();
                let parent_path = prefix.to_vec();
                let shared = req.submenu_open_path();
                out.push(ContextMenuEntry::item(
                    format!("popup-menu-submenu-{div_prefix}{idx}"),
                    format!("{title}{}", if is_open { " ▾" } else { " ▸" }),
                    &icons::ARROW_RIGHT,
                    theme::current_accent(0),
                    *enabled,
                    false,
                    None,
                    enabled.then_some(move |_s: &mut AppState, _tx: &mut Tx| {
                        let mut current = shared.borrow_mut();
                        if current.starts_with(&toggle_path) {
                            *current = parent_path.clone();
                        } else {
                            *current = toggle_path.clone();
                        }
                    }),
                ));
                if *enabled && is_open {
                    populate_entries(req, menu, &path, open_path, out);
                }
            }
            _ => {}
        }
    }
}

fn item_visual(item: &PopupItem, fallback: Color) -> (&'static Icon, Color) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    if item.is_destructive() {
        let icon = match item.id() {
            "delete" | "clear" => &icons::TRASH,
            "dismiss" | "close-viewer" => &icons::CLOSE,
            _ => &icons::TRASH,
        };
        return (icon, red);
    }
    let id = item.id();
    match id {
        "cut" => (&icons::CUT, blue),
        "copy" => (&icons::COPY, blue),
        "paste" => (&icons::PASTE, green),
        "select-all" => (&icons::SELECT_ALL, blue),
        "undo" => (&icons::UNDO, blue),
        "redo" => (&icons::REDO, blue),
        "delete" | "clear" => (&icons::TRASH, red),
        "open-link" => (&icons::EXTERNAL_LINK, blue),
        "copy-link" => (&icons::LINK, blue),
        "save-image-as" => (&icons::DOWNLOAD, green),
        "copy-image" => (&icons::IMAGE, blue),
        "copy-image-address" => (&icons::LINK, blue),
        "open-image-viewer" => (&icons::EYE, blue),
        "send-message" => (&icons::SEND, green),
        "zoom-in" => (&icons::ZOOM_IN, blue),
        "zoom-out" => (&icons::ZOOM_OUT, blue),
        "rotate-cw" => (&icons::ROTATE_CW, blue),
        "rotate-ccw" => (&icons::ROTATE_CCW, blue),
        "reset-view" => (&icons::REFRESH, blue),
        "dismiss" | "close-viewer" => (&icons::CLOSE, red),
        "spellcheck" => (&icons::CHECK, green),
        _ if id.ends_with("-open-link") => (&icons::EXTERNAL_LINK, blue),
        _ if id.ends_with("-copy-link") => (&icons::LINK, blue),
        _ if id.ends_with("-select-all") => (&icons::SELECT_ALL, blue),
        _ if id.contains("quote") => (&icons::QUOTE, blue),
        _ if id.contains("copy") => (&icons::COPY, blue),
        _ if item.is_checked() => (&icons::CHECK, green),
        _ => (&icons::ARROW_RIGHT, fallback),
    }
}

fn format_shortcut(shortcut: &rune::Shortcut) -> String {
    let raw = shortcut.to_string();
    raw.split('+')
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "mod" | "ctrl" | "control" => "Ctrl".to_owned(),
            "cmd" | "super" | "meta" => "Cmd".to_owned(),
            "shift" => "Shift".to_owned(),
            "alt" | "option" => "Alt".to_owned(),
            other if other.len() == 1 => other.to_ascii_uppercase(),
            other => {
                let mut chars = other.chars();
                match chars.next() {
                    Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}
