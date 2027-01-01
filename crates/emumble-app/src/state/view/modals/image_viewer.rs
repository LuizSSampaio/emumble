//! Full-resolution lightbox modal for zooming, panning, and rotating chat images.

use rune::tok::{self, type_};
use rune::{
    Color, Cursor, Drag, El, GesturePhase, Key, KeyEvent, MagnifyEvent, Phase, RotateEvent,
    SurfaceFit, WheelEvent, col, el, icon, row, text,
};

use super::super::super::models::{ChatImageViewerState, ImageViewerAction};
use super::super::super::{AppState, UiAction, theme};
use super::super::widgets::{badge, close_button};
use super::super::{chat, icons};

mod toolbar;

const WHEEL_ZOOM_BASE: f32 = 1.2;
const WHEEL_PIXEL_DIVISOR: f32 = 40.0;

pub(super) fn render(s: &AppState) -> Option<El> {
    let viewer = s.chat.image_viewer.as_ref()?;
    let t = theme::current_theme();
    let image_and_bytes = chat::viewer_image_with_bytes(&viewer.src);
    let image = image_and_bytes.as_ref().map(|(img, _)| img);
    let dimensions = image.and_then(|img| img.size());

    let header = render_header(viewer, dimensions);
    let viewport = render_viewport(viewer, image_and_bytes.clone());
    let controls = toolbar::render(viewer);

    let dialog = col()
        .key("image-viewer-dialog")
        .role("dialog")
        .label("Chat image viewer")
        .w(880.0)
        .max_w_frac(0.92)
        .h(640.0)
        .max_h_frac(0.90)
        .padding(theme::current_space(tok::space::S3))
        .gap(theme::current_space(tok::space::S3))
        .radius(tok::radius::LG)
        .clip_rounded(tok::radius::LG)
        .fill(t.card)
        .border(1.0, t.card_border)
        .shadow(14.0, 42.0, t.shadow)
        .shadow(2.0, 8.0, t.shadow_soft)
        .modal(true, |s: &mut AppState| {
            s.dispatch(UiAction::ImageViewer(ImageViewerAction::Close));
        })
        .on_escape(|s: &mut AppState, _| {
            s.dispatch(UiAction::ImageViewer(ImageViewerAction::Close));
        })
        .focus_return(viewer.return_focus_key.clone())
        .key_layer(handle_viewer_key)
        .child(header)
        .child(viewport)
        .child(controls);

    let scrim = if theme::current_dark() {
        Color::BLACK.alpha(0.72)
    } else {
        Color::BLACK.alpha(0.42)
    };
    Some(
        el().key("image-viewer-backdrop")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(scrim)
            .child(dialog),
    )
}

fn render_header(viewer: &ChatImageViewerState, dimensions: Option<[u32; 2]>) -> El {
    let t = theme::current_theme();
    let title = match viewer.sender.as_deref() {
        Some(sender) if !sender.trim().is_empty() => format!("Image from {sender}"),
        _ => "Image Preview".to_owned(),
    };
    let mut left = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S2))
        .items_center()
        .child(
            icon(&icons::IMAGE, 16.0)
                .key("image-viewer-title-icon")
                .color(theme::current_accent(4)),
        )
        .child(
            text(title)
                .key("image-viewer-title")
                .grow(1.0)
                .min_w(0.0)
                .font(type_::TITLE)
                .color(t.text)
                .truncate(),
        );
    if let Some([w, h]) = dimensions {
        left = left.child(badge(
            "image-viewer-dimensions",
            format!("{w} × {h}"),
            t.text_secondary,
            t.control_track,
        ));
    }
    row()
        .key("image-viewer-header")
        .w_full()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S2))
        .items_center()
        .justify_between()
        .child(left)
        .child(close_button(
            "image-viewer-close",
            UiAction::ImageViewer(ImageViewerAction::Close),
        ))
}

fn render_viewport(
    viewer: &ChatImageViewerState,
    image_and_bytes: Option<(rune::Image, std::sync::Arc<[u8]>)>,
) -> El {
    let t = theme::current_theme();
    let image = image_and_bytes.as_ref().map(|(img, _)| img);
    let natural = image.and_then(|img| img.size());
    let [base_w, base_h] = viewer.fitted_image_size(natural);
    let pan = viewer.pan();
    let can_pan = viewer.zoom() > 1.0;

    let content = match image {
        Some(img) => {
            let pixels = img.pixels().clone();
            el().key("image-viewer-pan")
                .center()
                .shrink_by(0.0)
                .offset(pan[0], pan[1])
                .child(
                    el().key("image-viewer-image")
                        .w(base_w)
                        .h(base_h)
                        .shrink_by(0.0)
                        .scale(viewer.zoom())
                        .rotate(viewer.rotation_radians())
                        .role("img")
                        .label("Zoomed chat image")
                        .pixels_fit(&pixels, SurfaceFit::Fit),
                )
        }
        None => text("Unable to decode image")
            .key("image-viewer-error")
            .font(type_::BODY)
            .color(t.text_secondary),
    };

    let viewport = el()
        .key("image-viewer-viewport")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .clip_rounded(tok::radius::MD)
        .fill(t.bg)
        .border(1.0, t.card_border)
        .cursor(if can_pan {
            Cursor::Grab
        } else {
            Cursor::ZoomIn
        })
        .on_layout(|s: &mut AppState, rect: [f32; 4]| {
            s.dispatch(UiAction::ImageViewer(ImageViewerAction::SetViewport {
                width: rect[2],
                height: rect[3],
            }));
        })
        .on_wheel(|s: &mut AppState, ev: WheelEvent, _| handle_wheel(s, ev))
        .on_magnify(|s: &mut AppState, ev: MagnifyEvent, _| {
            if ev.delta.is_finite() && ev.delta.abs() > f32::EPSILON {
                let factor = (1.0 + ev.delta).max(0.1);
                s.dispatch(UiAction::ImageViewer(ImageViewerAction::ZoomByFactor(
                    factor,
                )));
            }
            true
        })
        .on_rotate(|s: &mut AppState, ev: RotateEvent, _| {
            s.dispatch(UiAction::ImageViewer(ImageViewerAction::RotateGesture {
                degrees: ev.degrees,
                ended: ev.phase == GesturePhase::Ended,
            }));
            true
        })
        .on_double_press(|s: &mut AppState| {
            s.dispatch(UiAction::ImageViewer(
                ImageViewerAction::ToggleDoubleClickZoom,
            ));
        })
        .on_drag(handle_pan_drag)
        .child(content);
    super::super::context_menu::attach_image_viewer_menu(viewport, image_and_bytes)
}

fn handle_wheel(s: &mut AppState, ev: WheelEvent) -> bool {
    if ev.touch {
        s.dispatch(UiAction::ImageViewer(ImageViewerAction::PanBy {
            dx: ev.dx,
            dy: ev.dy,
        }));
        return true;
    }
    if ev.momentum {
        return true;
    }
    if let Some(ticks) = ev.ticks {
        if ticks.is_finite() && ticks != 0.0 {
            let factor = WHEEL_ZOOM_BASE.powf(ticks.clamp(-4.0, 4.0));
            s.dispatch(UiAction::ImageViewer(ImageViewerAction::ZoomByFactor(
                factor,
            )));
        }
    } else {
        let dy = ev.unrouted_dy.unwrap_or(ev.dy);
        if dy.is_finite() && dy != 0.0 {
            let factor = WHEEL_ZOOM_BASE.powf((dy / WHEEL_PIXEL_DIVISOR).clamp(-3.0, 3.0));
            s.dispatch(UiAction::ImageViewer(ImageViewerAction::ZoomByFactor(
                factor,
            )));
        }
    }
    true
}

fn handle_pan_drag(s: &mut AppState, drag: &mut Drag, _tx: &mut rune::Tx) {
    let Some(viewer) = s.chat.image_viewer.as_ref() else {
        return;
    };
    match drag.phase {
        Phase::Down => {
            drag.set_data_xy(viewer.pan());
        }
        Phase::Move => {
            if viewer.zoom() > 1.0 {
                let [start_x, start_y] = drag.data_xy();
                s.dispatch(UiAction::ImageViewer(ImageViewerAction::SetPan {
                    x: start_x + drag.dx,
                    y: start_y + drag.dy,
                }));
            }
        }
        Phase::Up => {
            if drag.cancelled() {
                let [start_x, start_y] = drag.data_xy();
                s.dispatch(UiAction::ImageViewer(ImageViewerAction::SetPan {
                    x: start_x,
                    y: start_y,
                }));
            }
        }
    }
}

fn handle_viewer_key(s: &mut AppState, ev: &KeyEvent, _tx: &mut rune::Tx) -> bool {
    let plain_mods = !ev.mods.ctrl && !ev.mods.logo && !ev.mods.alt;
    let action = match (&ev.key, ev.mods.shift) {
        (Key::Command('+' | '='), _) => ImageViewerAction::ZoomIn,
        (Key::Command('-'), _) => ImageViewerAction::ZoomOut,
        (Key::Command('0'), _) => ImageViewerAction::ResetView,
        (Key::Text(t), _) if plain_mods && (t == "+" || t == "=") => ImageViewerAction::ZoomIn,
        (Key::Text(t), _) if plain_mods && (t == "-" || t == "_") => ImageViewerAction::ZoomOut,
        (Key::Text(t), _) if plain_mods && t == "0" => ImageViewerAction::ResetView,
        (Key::Text(t), true) if plain_mods && t.eq_ignore_ascii_case("r") => {
            ImageViewerAction::RotateCounterClockwise
        }
        (Key::Text(t), _) if plain_mods && t == "R" => ImageViewerAction::RotateCounterClockwise,
        (Key::Text(t), false) if plain_mods && t == "r" => ImageViewerAction::RotateClockwise,
        _ => return false,
    };
    s.dispatch(UiAction::ImageViewer(action));
    true
}
