//! Context menu attachment for the chat image viewer lightbox.

use std::sync::Arc;

use rune::{El, Image, ImageMenu, PopupEntry, PopupItem, PopupMenu};

use super::super::super::super::models::ImageViewerAction;
use super::super::super::super::{AppState, UiAction};

fn build_viewer_menu(incoming: PopupMenu) -> PopupMenu {
    let mut menu = PopupMenu::new();
    for entry in incoming.entries().iter().cloned() {
        if let PopupEntry::Item(item) = entry {
            menu = menu.item(item);
        }
    }
    if !menu.entries().is_empty() {
        menu = menu.separator();
    }
    menu.item(PopupItem::new("zoom-in", "Zoom In"))
        .item(PopupItem::new("zoom-out", "Zoom Out"))
        .item(PopupItem::new("reset-view", "Reset View"))
        .separator()
        .item(PopupItem::new("rotate-cw", "Rotate Clockwise"))
        .item(PopupItem::new("rotate-ccw", "Rotate Counter-Clockwise"))
        .separator()
        .item(PopupItem::new("close-viewer", "Close Viewer").destructive(true))
}

fn dispatch_viewer_item(s: &mut AppState, id: &str) {
    let action = match id {
        "zoom-in" => ImageViewerAction::ZoomIn,
        "zoom-out" => ImageViewerAction::ZoomOut,
        "reset-view" => ImageViewerAction::ResetView,
        "rotate-cw" => ImageViewerAction::RotateClockwise,
        "rotate-ccw" => ImageViewerAction::RotateCounterClockwise,
        "close-viewer" => ImageViewerAction::Close,
        _ => return,
    };
    s.dispatch(UiAction::ImageViewer(action));
}

/// Attaches image Save/Copy plus Zoom/Rotate/Close context-menu actions to the lightbox viewport.
pub(in crate::state::view) fn attach_image_viewer_menu(
    viewport: El,
    image_and_bytes: Option<(Image, Arc<[u8]>)>,
) -> El {
    match image_and_bytes {
        Some((img, bytes)) => viewport
            .image_menu(ImageMenu::new(&img).save_bytes(bytes))
            .selection_menu(
                |_s: &AppState, _ctx, incoming| build_viewer_menu(incoming),
                |s: &mut AppState, id, _ctx, _tx| dispatch_viewer_item(s, id),
            ),
        None => viewport.on_secondary_press(|_s: &mut AppState, press, tx| {
            tx.popup_menu(
                build_viewer_menu(PopupMenu::new()),
                (press.x, press.y),
                |s: &mut AppState, picked, _tx| {
                    if let Some(id) = picked {
                        dispatch_viewer_item(s, id);
                    }
                },
            );
        }),
    }
}
