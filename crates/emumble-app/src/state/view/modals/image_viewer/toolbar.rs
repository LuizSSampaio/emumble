//! Toolbar controls and shortcut hint caption for the chat image viewer modal.

use rune::tok::{self, type_};
use rune::{El, col, row, text};

use crate::state::models::{ChatImageViewerState, ImageViewerAction};
use crate::state::view::icons;
use crate::state::view::widgets::{
    badge, button_enabled, icon_button, icon_button_enabled, icon_hover_button_enabled,
};
use crate::state::{UiAction, theme};

pub(super) fn render(viewer: &ChatImageViewerState) -> El {
    let t = theme::current_theme();
    let zoom_group = row()
        .key("image-viewer-zoom-controls")
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .child(icon_hover_button_enabled(
            "image-viewer-zoom-out",
            "image-viewer-zoom-out-icon",
            "Zoom out",
            &icons::ZOOM_OUT,
            t.text,
            UiAction::ImageViewer(ImageViewerAction::ZoomOut),
            viewer.can_zoom_out(),
        ))
        .child(
            button_enabled(
                "image-viewer-zoom-level",
                format!("{}%", viewer.zoom_percent()),
                UiAction::ImageViewer(ImageViewerAction::ResetZoom),
                viewer.can_reset_zoom(),
            )
            .help("Click to reset zoom to 100%"),
        )
        .child(icon_hover_button_enabled(
            "image-viewer-zoom-in",
            "image-viewer-zoom-in-icon",
            "Zoom in",
            &icons::ZOOM_IN,
            t.text,
            UiAction::ImageViewer(ImageViewerAction::ZoomIn),
            viewer.can_zoom_in(),
        ));

    let rotate_group = row()
        .key("image-viewer-rotate-controls")
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .child(icon_button(
            "image-viewer-rotate-left",
            "image-viewer-rotate-left-icon",
            "Rotate Left",
            &icons::ROTATE_CCW,
            theme::current_accent(0),
            UiAction::ImageViewer(ImageViewerAction::RotateCounterClockwise),
        ))
        .child(badge(
            "image-viewer-rotation-angle",
            format!("{}°", viewer.rotation_degrees()),
            theme::current_accent(0),
            t.control_track,
        ))
        .child(icon_button(
            "image-viewer-rotate-right",
            "image-viewer-rotate-right-icon",
            "Rotate Right",
            &icons::ROTATE_CW,
            theme::current_accent(0),
            UiAction::ImageViewer(ImageViewerAction::RotateClockwise),
        ));

    let reset_button = icon_button_enabled(
        "image-viewer-reset",
        "image-viewer-reset-icon",
        "Reset",
        &icons::REFRESH,
        t.text_secondary,
        UiAction::ImageViewer(ImageViewerAction::ResetView),
        viewer.can_reset_view(),
    );

    col()
        .w_full()
        .gap(theme::current_space(tok::space::S1))
        .child(
            row()
                .key("image-viewer-toolbar")
                .w_full()
                .min_w(0.0)
                .gap(theme::current_space(tok::space::S2))
                .items_center()
                .justify_between()
                .flex_wrap()
                .child(zoom_group)
                .child(rotate_group)
                .child(reset_button),
        )
        .child(
            text("Scroll or +/- to zoom · Drag to pan · R / Shift+R to rotate · 0 to reset · Esc to close")
                .key("image-viewer-hint")
                .font(type_::MONO_CAPTION)
                .color(t.text_secondary)
                .wrap_anywhere(),
        )
}
