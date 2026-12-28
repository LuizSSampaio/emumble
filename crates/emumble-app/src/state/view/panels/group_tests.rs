//! Focused tests for grouped panel layout and shared divisors.

use rune::{Cx, Env, Runtime, col};

use super::resizable_panel_group;
use crate::state::{AppState, PanelAxis};

fn panel_body(key: &'static str) -> rune::El {
    col().key(key).fill(rune::Color::WHITE)
}

fn group_view(s: &AppState, axis: PanelAxis, ids: &[&'static str]) -> rune::El {
    let panels: Vec<(&str, rune::El)> = ids.iter().map(|id| (*id, panel_body(id))).collect();
    col()
        .key("group-root")
        .size(400.0, 792.0)
        .child(resizable_panel_group(s, "test-group", axis, panels))
}

fn view_two(s: &AppState, _: &mut Cx<AppState>) -> rune::El {
    group_view(s, PanelAxis::Height, &["a", "b"])
}

fn view_three(s: &AppState, _: &mut Cx<AppState>) -> rune::El {
    group_view(s, PanelAxis::Height, &["a", "b", "c"])
}

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect
}

fn drag(rt: &mut Runtime<AppState>, handle: &str, dy: f32) {
    let r = rect(rt, handle);
    let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(x, y + dy);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y + dy);
    rt.frame(1.0 / 60.0);
}

fn runtime(view: fn(&AppState, &mut Cx<AppState>) -> rune::El) -> Runtime<AppState> {
    let mut rt = Runtime::new(
        AppState::default(),
        view,
        (400.0, 792.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.settle_all();
    rt
}

#[test]
fn two_panels_render_a_single_divisor_and_fill_the_area() {
    let mut rt = runtime(view_two);
    rt.frame(0.0);
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.key.as_deref() == Some("a-resize-handle"))
    );
    assert!(
        rt.elements()
            .iter()
            .all(|el| el.key.as_deref() != Some("b-resize-handle"))
    );
    assert_eq!(rect(&rt, "a")[3], 393.0);
    assert_eq!(rect(&rt, "b")[3], 393.0);
    assert_eq!(rect(&rt, "a")[3] + rect(&rt, "b")[3] + 6.0, 792.0);
}

#[test]
fn three_panels_render_two_divisors_and_no_trailing_handle() {
    let mut rt = runtime(view_three);
    rt.frame(0.0);
    let handles = rt
        .elements()
        .into_iter()
        .filter_map(|el| el.key)
        .filter(|key| key.ends_with("-resize-handle"))
        .count();
    assert_eq!(handles, 2);
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.key.as_deref() == Some("a-resize-handle"))
    );
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.key.as_deref() == Some("b-resize-handle"))
    );
    assert!(
        rt.elements()
            .iter()
            .all(|el| el.key.as_deref() != Some("c-resize-handle"))
    );
    let total = rect(&rt, "a")[3] + rect(&rt, "b")[3] + rect(&rt, "c")[3] + 12.0;
    assert_eq!(total, 792.0);
}

#[test]
fn dragging_a_divider_moves_boundary_and_preserves_total_area() {
    let mut rt = runtime(view_three);
    rt.frame(0.0);
    drag(&mut rt, "a-resize-handle", 40.0);
    rt.settle_all();
    assert_eq!(rect(&rt, "a")[3], 300.0);
    assert_eq!(rect(&rt, "b")[3], 220.0);
    assert_eq!(rect(&rt, "c")[3], 260.0);
    let total = rect(&rt, "a")[3] + rect(&rt, "b")[3] + rect(&rt, "c")[3] + 12.0;
    assert_eq!(total, 792.0);
    drag(&mut rt, "b-resize-handle", 30.0);
    rt.settle_all();
    assert_eq!(rect(&rt, "a")[3], 300.0);
    assert_eq!(rect(&rt, "b")[3], 250.0);
    assert_eq!(rect(&rt, "c")[3], 230.0);
}

#[test]
fn cancelled_divider_drag_restores_both_neighbors() {
    let mut rt = runtime(view_three);
    rt.frame(0.0);
    let r = rect(&rt, "a-resize-handle");
    let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(x, y + 50.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rect(&rt, "a")[3], 310.0);
    rt.cancel_pointer();
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(rect(&rt, "a")[3], 260.0);
    assert_eq!(rect(&rt, "b")[3], 260.0);
}
