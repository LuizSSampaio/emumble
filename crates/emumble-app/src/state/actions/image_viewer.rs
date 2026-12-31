//! Reducers for the chat image zoom/rotate viewer modal.

use super::super::models::{ChatImageViewerState, ImageViewerAction};
use super::{AppState, UiAction};

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    let UiAction::ImageViewer(action) = action else {
        unreachable!("non-image-viewer action routed to actions::image_viewer")
    };
    match action {
        ImageViewerAction::Open {
            src,
            sender,
            return_focus_key,
        } => {
            if emumble_mumble::decode_image_data_uri(&src).is_none() {
                return false;
            }
            state.chat.image_viewer =
                Some(ChatImageViewerState::open(src, sender, return_focus_key));
            state.context_menu = None;
            state.channel_tree.context_menu = None;
            state.chat.emoji_picker_open = false;
            true
        }
        ImageViewerAction::Close => state.chat.image_viewer.take().is_some(),
        other => {
            let Some(viewer) = state.chat.image_viewer.as_mut() else {
                return false;
            };
            match other {
                ImageViewerAction::ZoomIn => viewer.zoom_in(),
                ImageViewerAction::ZoomOut => viewer.zoom_out(),
                ImageViewerAction::ZoomByFactor(factor) => viewer.zoom_by_factor(factor),
                ImageViewerAction::ToggleDoubleClickZoom => viewer.toggle_double_click_zoom(),
                ImageViewerAction::ResetZoom => viewer.reset_zoom(),
                ImageViewerAction::RotateClockwise => viewer.rotate_clockwise(),
                ImageViewerAction::RotateCounterClockwise => viewer.rotate_counter_clockwise(),
                ImageViewerAction::RotateGesture { degrees, ended } => {
                    viewer.apply_rotate_gesture(degrees, ended)
                }
                ImageViewerAction::SetPan { x, y } => viewer.set_pan(x, y),
                ImageViewerAction::PanBy { dx, dy } => viewer.pan_by(dx, dy),
                ImageViewerAction::SetViewport { width, height } => {
                    viewer.set_viewport(width, height)
                }
                ImageViewerAction::ResetView => viewer.reset_view(),
                ImageViewerAction::Open { .. } | ImageViewerAction::Close => unreachable!(),
            }
        }
    }
}
