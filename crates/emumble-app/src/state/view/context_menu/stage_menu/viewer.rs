//! Context menu attachment for the chat image viewer lightbox.

use std::sync::Arc;

use rune::{El, Image, ImageMenu, PopupEntry, PopupItem, PopupMenu};

use super::super::super::super::models::{ChatImageViewerState, ImageViewerAction};
use super::super::super::super::{AppState, UiAction};

fn build_viewer_menu(s: &AppState, incoming: PopupMenu) -> PopupMenu {
    let mut menu = PopupMenu::new();
    for entry in incoming.entries().iter().cloned() {
        if let PopupEntry::Item(item) = entry {
            menu = menu.item(item);
        }
    }
    if !menu.entries().is_empty() {
        menu = menu.separator();
    }
    let viewer = s.chat.image_viewer.as_ref();
    let can_zoom_in = viewer.is_some_and(ChatImageViewerState::can_zoom_in);
    let can_zoom_out = viewer.is_some_and(ChatImageViewerState::can_zoom_out);
    let can_reset = viewer.is_some_and(ChatImageViewerState::can_reset_view);
    menu.item(PopupItem::new("zoom-in", "Zoom In").enabled(can_zoom_in))
        .item(PopupItem::new("zoom-out", "Zoom Out").enabled(can_zoom_out))
        .item(PopupItem::new("reset-view", "Reset View").enabled(can_reset))
        .separator()
        .item(PopupItem::new("rotate-cw", "Rotate Clockwise").enabled(viewer.is_some()))
        .item(PopupItem::new("rotate-ccw", "Rotate Counter-Clockwise").enabled(viewer.is_some()))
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
                |s: &AppState, _ctx, incoming| build_viewer_menu(s, incoming),
                |s: &mut AppState, id, _ctx, _tx| dispatch_viewer_item(s, id),
            ),
        None => viewport.on_secondary_press(|s: &mut AppState, press, tx| {
            tx.popup_menu(
                build_viewer_menu(s, PopupMenu::new()),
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
