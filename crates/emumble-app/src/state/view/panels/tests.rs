use rune::{Cx, Env, Runtime, col};

use super::*;
use crate::state::{DEFAULT_PANEL_SIZE, MAX_PANEL_SIZE, MIN_PANEL_SIZE};

fn panel_view(s: &AppState, panel_id: &str, axis: PanelAxis) -> El {
    col()
        .key("test-root")
        .size(1200.0, 1200.0)
        .children(resizable_panel(
            s,
            panel_id,
            axis,
            col().key(panel_id).fill(rune::Color::WHITE),
        ))
}

fn view_width(s: &AppState, _: &mut Cx<AppState>) -> El {
    panel_view(s, "brand-new-panel", PanelAxis::Width)
}

fn view_height(s: &AppState, _: &mut Cx<AppState>) -> El {
    panel_view(s, "vertical-panel", PanelAxis::Height)
}

fn view_clamp(s: &AppState, _: &mut Cx<AppState>) -> El {
    panel_view(s, "clamp-panel", PanelAxis::Width)
}

fn drag_handle(rt: &mut Runtime<AppState>, handle_key: &str, dx: f32, dy: f32) {
    rt.frame(0.0);
    let rect = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(handle_key))
        .expect("resize handle should render")
        .rect;
    let (x, y) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(x + dx, y + dy);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + dx, y + dy);
    rt.frame(1.0 / 60.0);
}

#[test]
fn new_unregistered_panel_gets_sized_and_resizable_by_default() {
    let mut rt = Runtime::new(
        AppState::default(),
        view_width as fn(&AppState, &mut Cx<AppState>) -> El,
        (1200.0, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let panel = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("brand-new-panel"))
        .expect("new panel should render");
    assert_eq!(panel.rect[2], DEFAULT_PANEL_SIZE);
    assert!(rt.state.is_panel_resizable("brand-new-panel"));
    assert!(
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref() == Some("brand-new-panel-resize-handle")),
        "new panel must include a resize handle automatically"
    );

    drag_handle(&mut rt, "brand-new-panel-resize-handle", 45.0, 0.0);
    assert_eq!(
        rt.state.panel_size("brand-new-panel"),
        DEFAULT_PANEL_SIZE + 45.0
    );
    let panel = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("brand-new-panel"))
        .expect("new panel should still render");
    assert_eq!(panel.rect[2], DEFAULT_PANEL_SIZE + 45.0);
}

#[test]
fn horizontal_and_vertical_panel_drag_track_pointer_on_the_matching_axis() {
    let mut horizontal = Runtime::new(
        AppState::default(),
        view_width as fn(&AppState, &mut Cx<AppState>) -> El,
        (1200.0, 1200.0),
        Env::new(true, 1.0),
    );
    drag_handle(&mut horizontal, "brand-new-panel-resize-handle", 30.0, 90.0);
    assert_eq!(
        horizontal.state.panel_size("brand-new-panel"),
        DEFAULT_PANEL_SIZE + 30.0
    );
    let panel = horizontal
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("brand-new-panel"))
        .expect("panel");
    assert_eq!(panel.rect[2], DEFAULT_PANEL_SIZE + 30.0);

    let mut vertical = Runtime::new(
        AppState::default(),
        view_height as fn(&AppState, &mut Cx<AppState>) -> El,
        (1200.0, 1200.0),
        Env::new(true, 1.0),
    );
    drag_handle(&mut vertical, "vertical-panel-resize-handle", 80.0, -25.0);
    assert_eq!(
        vertical.state.panel_size("vertical-panel"),
        DEFAULT_PANEL_SIZE - 25.0
    );
    let panel = vertical
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("vertical-panel"))
        .expect("panel");
    assert_eq!(panel.rect[3], DEFAULT_PANEL_SIZE - 25.0);
}

#[test]
fn dragging_beyond_bounds_clamps_and_cancelled_drag_restores_start_size() {
    let mut rt = Runtime::new(
        AppState::default(),
        view_clamp as fn(&AppState, &mut Cx<AppState>) -> El,
        (4000.0, 1200.0),
        Env::new(true, 1.0),
    );
    drag_handle(&mut rt, "clamp-panel-resize-handle", 10_000.0, 0.0);
    assert_eq!(rt.state.panel_size("clamp-panel"), MAX_PANEL_SIZE);

    rt.update(|state, _| {
        state.resize_panel("clamp-panel", 300.0);
    });
    rt.frame(0.0);
    let rect = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("clamp-panel-resize-handle"))
        .expect("handle")
        .rect;
    let (x, y) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(x + 50.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.panel_size("clamp-panel"), 350.0);
    rt.cancel_pointer();
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.panel_size("clamp-panel"), 300.0);

    rt.state.resize_panel("clamp-panel", 1.0);
    assert_eq!(rt.state.panel_size("clamp-panel"), MIN_PANEL_SIZE);
}
