//! Generic resizable panel wrapper and drag handle shared by every UI panel.

use rune::{Anim, Cursor, Drag, El, Phase, Tx, el};

use super::super::AppState;
use super::super::models::{PANEL_RESIZE_HANDLE_THICKNESS, PanelAxis, panel_resize_handle_key};
use super::super::theme;

/// Wraps `body` as a resizable panel and returns the sized panel followed by its drag handle.
///
/// Every panel rendered through this function is resizable by default and gets an entry in
/// [`AppState::panels`] lazily on first resize, so newly added panels need no extra wiring.
pub(super) fn resizable_panel(s: &AppState, panel_id: &str, axis: PanelAxis, body: El) -> [El; 2] {
    let size = s.panel_size(panel_id);
    let panel = match axis {
        PanelAxis::Width => body.w(size).min_w(size).max_w(size),
        PanelAxis::Height => body.h(size).min_h(size).max_h(size),
    };
    [panel, resize_handle(panel_id, axis)]
}

fn resize_handle(panel_id: &str, axis: PanelAxis) -> El {
    let t = theme::current_theme();
    let drag_panel_id = panel_id.to_owned();
    let handle = el()
        .key(panel_resize_handle_key(panel_id))
        .radius(3.0)
        .fill(t.card_border)
        .hover(theme::current_accent(4))
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(match axis {
            PanelAxis::Width => Cursor::ResizeEw,
            PanelAxis::Height => Cursor::ResizeNs,
        })
        .on_drag(move |s: &mut AppState, drag: &mut Drag, _tx: &mut Tx| {
            let delta = match axis {
                PanelAxis::Width => drag.dx,
                PanelAxis::Height => drag.dy,
            };
            let start = drag.data_rect()[0];
            match drag.phase {
                Phase::Down => {
                    let current = s.panel_size(&drag_panel_id);
                    drag.set_data_rect([current, 0.0, 0.0, 0.0]);
                }
                Phase::Move => {
                    s.resize_panel(&drag_panel_id, start + delta);
                }
                Phase::Up => {
                    let target = if drag.cancelled() {
                        start
                    } else {
                        start + delta
                    };
                    s.resize_panel(&drag_panel_id, target);
                }
            }
        });
    match axis {
        PanelAxis::Width => handle.w(PANEL_RESIZE_HANDLE_THICKNESS).h_full(),
        PanelAxis::Height => handle.w_full().h(PANEL_RESIZE_HANDLE_THICKNESS),
    }
}

#[cfg(test)]
#[path = "panels/tests.rs"]
mod tests;
