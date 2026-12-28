//! Generic resizable panel wrapper, grouped layout, and drag handles shared by every UI panel.

use rune::{Anim, Cursor, Drag, El, Phase, Tx, col, el, row};

use super::super::AppState;
use super::super::models::{
    MAX_PANEL_SIZE, MIN_PANEL_SIZE, PANEL_RESIZE_HANDLE_THICKNESS, PanelAxis,
    panel_resize_handle_key,
};
use super::super::theme;

/// Wraps `body` as a standalone resizable panel followed by its drag handle.
///
/// Every panel rendered through this function is resizable by default and gets an entry in
/// [`AppState::panels`] lazily on first resize, so newly added panels need no extra wiring.
pub(super) fn resizable_panel(s: &AppState, panel_id: &str, axis: PanelAxis, body: El) -> [El; 2] {
    let size = s.panel_size(panel_id);
    let panel = match axis {
        PanelAxis::Width => body
            .w(size)
            .min_w(MIN_PANEL_SIZE)
            .max_w(MAX_PANEL_SIZE)
            .shrink(),
        PanelAxis::Height => body
            .h(size)
            .min_h(MIN_PANEL_SIZE)
            .max_h(MAX_PANEL_SIZE)
            .shrink(),
    };
    [panel, resize_handle(panel_id, axis)]
}

/// Lays out `panels` in order with exactly `panels.len() - 1` dividers between them.
///
/// Panel sizes grow proportionally to the shared group extent, so the group always fills its
/// available area without scrolling.
pub(super) fn resizable_panel_group(
    s: &AppState,
    group_key: &str,
    axis: PanelAxis,
    panels: Vec<(&str, El)>,
) -> El {
    let panel_ids: Vec<String> = panels.iter().map(|(id, _)| (*id).to_owned()).collect();
    let mut group = match axis {
        PanelAxis::Width => row(),
        PanelAxis::Height => col(),
    }
    .key(group_key)
    .w_full()
    .h_full()
    .grow(1.0)
    .min_w(0.0)
    .min_h(0.0);
    group = match axis {
        PanelAxis::Width => group.clip_x(),
        PanelAxis::Height => group.clip_y(),
    };
    let layout_key = group_key.to_owned();
    group = group.on_layout(move |s: &mut AppState, rect: [f32; 4]| {
        let extent = match axis {
            PanelAxis::Width => rect[2],
            PanelAxis::Height => rect[3],
        };
        s.set_panel_group_extent(&layout_key, extent);
    });

    let count = panel_ids.len();
    for (index, (panel_id, body)) in panels.into_iter().enumerate() {
        let weight = s.panel_size(panel_id).max(1.0);
        let body = body.w_full().h_full().min_w(0.0).min_h(0.0);
        let panel = match axis {
            PanelAxis::Width => el().grow(weight).min_w(0.0).h_full().clip_x().child(body),
            PanelAxis::Height => el().grow(weight).min_h(0.0).w_full().clip_y().child(body),
        };
        group = group.child(panel);
        if index + 1 < count {
            group = group.child(divider_handle(group_key, &panel_ids, index, axis));
        }
    }
    group
}

fn handle_el(panel_id: &str, axis: PanelAxis) -> El {
    let t = theme::current_theme();
    el().key(panel_resize_handle_key(panel_id))
        .radius(3.0)
        .fill(t.card_border)
        .hover(theme::current_accent(4))
        .hover_motion(Anim::INSTANT, Anim::INSTANT)
        .cursor(match axis {
            PanelAxis::Width => Cursor::ResizeEw,
            PanelAxis::Height => Cursor::ResizeNs,
        })
        .shrink_by(0.0)
}

fn resize_handle(panel_id: &str, axis: PanelAxis) -> El {
    let drag_panel_id = panel_id.to_owned();
    let handle = handle_el(panel_id, axis).on_drag(
        move |s: &mut AppState, drag: &mut Drag, _tx: &mut Tx| {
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
        },
    );
    match axis {
        PanelAxis::Width => handle.w(PANEL_RESIZE_HANDLE_THICKNESS).h_full(),
        PanelAxis::Height => handle.w_full().h(PANEL_RESIZE_HANDLE_THICKNESS),
    }
}

fn divider_handle(
    group_key: &str,
    panel_ids: &[String],
    divider_index: usize,
    axis: PanelAxis,
) -> El {
    let drag_group_key = group_key.to_owned();
    let drag_panel_ids = panel_ids.to_vec();
    let handle = handle_el(&panel_ids[divider_index], axis).on_drag(
        move |s: &mut AppState, drag: &mut Drag, _tx: &mut Tx| {
            let delta = match axis {
                PanelAxis::Width => drag.dx,
                PanelAxis::Height => drag.dy,
            };
            match drag.phase {
                Phase::Down => {
                    let start_a = s.panel_size(&drag_panel_ids[divider_index]);
                    let start_b = s.panel_size(&drag_panel_ids[divider_index + 1]);
                    drag.set_data_rect([start_a, start_b, 0.0, 0.0]);
                }
                Phase::Move => {
                    let data = drag.data_rect();
                    s.resize_panel_divider(
                        &drag_group_key,
                        &drag_panel_ids,
                        divider_index,
                        data[0],
                        data[1],
                        delta,
                    );
                }
                Phase::Up => {
                    let data = drag.data_rect();
                    let target = if drag.cancelled() { 0.0 } else { delta };
                    s.resize_panel_divider(
                        &drag_group_key,
                        &drag_panel_ids,
                        divider_index,
                        data[0],
                        data[1],
                        target,
                    );
                }
            }
        },
    );
    match axis {
        PanelAxis::Width => handle.w(PANEL_RESIZE_HANDLE_THICKNESS).h_full(),
        PanelAxis::Height => handle.w_full().h(PANEL_RESIZE_HANDLE_THICKNESS),
    }
}

#[cfg(test)]
#[path = "panels/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "panels/group_tests.rs"]
mod group_tests;
