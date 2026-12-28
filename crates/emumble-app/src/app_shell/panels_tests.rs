//! End-to-end UI tests for resizing panels and grouped panel divisors.

use emumble_app::state::{
    AppState, DEFAULT_PANEL_SIZE, MIN_PANEL_SIZE, PanelAxis, panel_resize_handle_key,
};
use emumble_core::{ConnectionPhase, VdoSignalingStateDto};
use rune::{Env, Runtime};

const WORKSPACE_PANELS: [&str; 5] = [
    "video-stage",
    "chat-panel",
    "audio-panel-card",
    "mumble-summary-card",
    "vdo-summary-card",
];
const SIDEBAR: &str = "channel-tree-sidebar";
const DIVIDER_SUFFIX: &str = "-resize-handle";

fn populated_state() -> AppState {
    let mut state = populated_session_state();
    state.settings.ui.show_mumble_session_summary = true;
    state.settings.ui.show_audio_voice_panel = true;
    state.settings.ui.show_vdo_debug_panel = true;
    state
}

fn populated_session_state() -> AppState {
    AppState {
        connection_phase: ConnectionPhase::Connected,
        vdo_signaling_state: VdoSignalingStateDto::Connected,
        ..AppState::default()
    }
}

fn runtime(state: AppState) -> Runtime<AppState> {
    runtime_sized(state, (1400.0, 4000.0))
}

fn runtime_sized(state: AppState, size: (f32, f32)) -> Runtime<AppState> {
    let spec = crate::shell_app_spec();
    Runtime::new(state, spec.view, size, Env::new(true, 1.0))
}

fn element_rect(rt: &Runtime<AppState>, key: &str) -> Result<[f32; 4], String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .map(|element| element.rect)
        .ok_or_else(|| format!("missing element {key:?}"))
}

fn drag_handle(rt: &mut Runtime<AppState>, handle_key: &str, dx: f32, dy: f32) {
    let rect = element_rect(rt, handle_key).expect("resize handle should render");
    assert!(
        rect[2] > 0.0 && rect[3] > 0.0,
        "handle {handle_key} has no size"
    );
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

fn approx(left: f32, right: f32) -> bool {
    (left - right).abs() <= 0.75
}

fn divider_keys(rt: &Runtime<AppState>) -> Vec<String> {
    let mut keys: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .filter(|key| key.ends_with(DIVIDER_SUFFIX))
        .collect();
    keys.sort();
    keys
}

fn workspace_panel_heights(rt: &Runtime<AppState>) -> Vec<(&'static str, f32)> {
    WORKSPACE_PANELS
        .iter()
        .filter_map(|panel_id| {
            element_rect(rt, panel_id)
                .ok()
                .map(|rect| (*panel_id, rect[3]))
        })
        .collect()
}

#[test]
fn every_visible_workspace_panel_gets_one_divisor_between_neighbors() {
    let mut rt = runtime(populated_state());
    rt.frame(0.0);
    rt.settle_all();
    for panel_id in WORKSPACE_PANELS {
        assert!(element_rect(&rt, panel_id).is_ok(), "missing {panel_id}");
        assert!(rt.state.is_panel_resizable(panel_id));
    }
    for panel_id in &WORKSPACE_PANELS[..WORKSPACE_PANELS.len() - 1] {
        let handle = panel_resize_handle_key(panel_id);
        assert!(
            element_rect(&rt, &handle).is_ok(),
            "missing divisor {handle}"
        );
    }
    assert!(
        element_rect(&rt, &panel_resize_handle_key("vdo-summary-card")).is_err(),
        "the last box must not have a trailing divisor"
    );
    assert_eq!(divider_keys(&rt).len(), 5);
}

#[test]
fn two_box_workspace_has_exactly_one_divisor() {
    let mut rt = runtime(AppState::default());
    rt.frame(0.0);
    rt.settle_all();
    for panel_id in ["video-stage", "chat-panel"] {
        assert!(element_rect(&rt, panel_id).is_ok());
    }
    assert!(element_rect(&rt, &panel_resize_handle_key("video-stage")).is_ok());
    assert!(element_rect(&rt, &panel_resize_handle_key("chat-panel")).is_err());
    let workspace_dividers: Vec<_> = divider_keys(&rt)
        .into_iter()
        .filter(|key| key != &panel_resize_handle_key(SIDEBAR))
        .collect();
    assert_eq!(workspace_dividers, ["video-stage-resize-handle"]);
}

#[test]
fn conditional_panels_join_the_group_without_extra_trailing_handles() {
    let mut hidden = runtime(populated_session_state());
    hidden.frame(0.0);
    hidden.settle_all();
    for panel_id in ["audio-panel-card", "mumble-summary-card"] {
        assert!(element_rect(&hidden, panel_id).is_err());
        assert!(element_rect(&hidden, &panel_resize_handle_key(panel_id)).is_err());
    }
    assert!(element_rect(&hidden, &panel_resize_handle_key("video-stage")).is_ok());
    assert!(element_rect(&hidden, &panel_resize_handle_key("chat-panel")).is_err());
    assert!(element_rect(&hidden, &panel_resize_handle_key("vdo-summary-card")).is_err());

    let mut shown = runtime(populated_state());
    shown.frame(0.0);
    shown.settle_all();
    for panel_id in WORKSPACE_PANELS {
        assert!(element_rect(&shown, panel_id).is_ok());
    }
    assert!(element_rect(&shown, &panel_resize_handle_key("chat-panel")).is_ok());
}

#[test]
fn workspace_panels_fill_app_area_without_overflow_or_scrolling() {
    let mut rt = runtime(populated_state());
    rt.frame(0.0);
    rt.settle_all();
    let workspace = element_rect(&rt, "workspace").expect("workspace");
    let root = element_rect(&rt, "app-root").expect("app-root");
    assert!(workspace[1] + workspace[3] <= root[1] + root[3] + 0.75);
    let heights: f32 = workspace_panel_heights(&rt).iter().map(|(_, h)| *h).sum();
    let dividers = (WORKSPACE_PANELS.len() - 1) as f32 * 6.0;
    assert!(
        approx(heights + dividers, workspace[3]),
        "heights={heights}, workspace={workspace:?}"
    );
    for panel_id in WORKSPACE_PANELS {
        let rect = element_rect(&rt, panel_id).expect("panel");
        assert!(rect[1] >= workspace[1] - 0.75);
        assert!(rect[1] + rect[3] <= workspace[1] + workspace[3] + 0.75);
    }
}

#[test]
fn dragging_workspace_divider_moves_only_the_two_neighbors_and_keeps_total_area() {
    let mut rt = runtime(populated_state());
    rt.frame(0.0);
    rt.settle_all();
    let before = workspace_panel_heights(&rt);
    let total_before: f32 = before.iter().map(|(_, h)| *h).sum();
    let delta = 24.0;

    drag_handle(&mut rt, "video-stage-resize-handle", 0.0, delta);
    rt.settle_all();
    let after = workspace_panel_heights(&rt);
    let total_after: f32 = after.iter().map(|(_, h)| *h).sum();
    assert!(approx(total_after, total_before));
    for ((id_before, height_before), (id_after, height_after)) in before.iter().zip(after.iter()) {
        assert_eq!(id_before, id_after);
        match *id_after {
            "video-stage" => assert!(approx(height_after - height_before, delta)),
            "chat-panel" => assert!(approx(height_after - height_before, -delta)),
            _ => assert!(approx(height_after - height_before, 0.0)),
        }
    }
}

#[test]
fn dragging_every_workspace_divider_preserves_bounds_and_area() {
    let mut rt = runtime(populated_state());
    rt.frame(0.0);
    rt.settle_all();
    for (index, panel_id) in WORKSPACE_PANELS.iter().enumerate().take(4) {
        let before = workspace_panel_heights(&rt);
        let total_before: f32 = before.iter().map(|(_, h)| *h).sum();
        let handle = panel_resize_handle_key(panel_id);
        drag_handle(&mut rt, &handle, 0.0, 16.0);
        rt.settle_all();
        let after = workspace_panel_heights(&rt);
        let total_after: f32 = after.iter().map(|(_, h)| *h).sum();
        assert!(approx(total_after, total_before));
        let before_height = before[index].1;
        let after_height = after[index].1;
        assert!(approx(after_height - before_height, 16.0));
        assert!(approx(after[index + 1].1 - before[index + 1].1, -16.0));
    }
}

#[test]
fn dividers_clamp_adjacent_panels_to_minimum_without_overflow() {
    let mut rt = runtime(populated_state());
    rt.frame(0.0);
    rt.settle_all();
    let total_before: f32 = workspace_panel_heights(&rt).iter().map(|(_, h)| *h).sum();
    drag_handle(&mut rt, "video-stage-resize-handle", 0.0, 4000.0);
    rt.settle_all();
    let after = workspace_panel_heights(&rt);
    let total_after: f32 = after.iter().map(|(_, h)| *h).sum();
    assert!(
        approx(after[1].1, MIN_PANEL_SIZE),
        "next panel must stop at min"
    );
    assert!(approx(total_after, total_before));
    let workspace = element_rect(&rt, "workspace").expect("workspace");
    for (id, _) in &after {
        let rect = element_rect(&rt, id).expect("panel");
        assert!(rect[1] + rect[3] <= workspace[1] + workspace[3] + 0.75);
    }
}

#[test]
fn sidebar_still_has_single_divisor_and_resets_to_default() {
    let handle = panel_resize_handle_key(SIDEBAR);
    let mut rt = runtime_sized(populated_state(), (5000.0, 4000.0));
    rt.frame(0.0);
    rt.settle_all();
    drag_handle(&mut rt, &handle, 4000.0, 0.0);
    assert!(rt.state.panel_size(SIDEBAR) > DEFAULT_PANEL_SIZE);
    rt.update(|state, _| {
        state.reset_panel_size(SIDEBAR);
    });
    rt.settle_all();
    rt.frame(0.0);
    let rect = element_rect(&rt, SIDEBAR).expect("sidebar should render");
    assert!(approx(rect[2], DEFAULT_PANEL_SIZE));
}

#[test]
fn resize_does_not_break_existing_panel_controls() {
    let mut rt = runtime(AppState::default());
    rt.frame(0.0);
    rt.settle_all();
    let handle = panel_resize_handle_key(SIDEBAR);
    drag_handle(&mut rt, &handle, -40.0, 0.0);
    assert!(approx(
        rt.state.panel_size(SIDEBAR),
        DEFAULT_PANEL_SIZE - 40.0
    ));

    rt.click("connect-bookmarks-button");
    assert!(rt.state.bookmarks_open);
}

#[test]
fn panel_axis_helpers_remain_stable() {
    assert_eq!(PanelAxis::Width, PanelAxis::default());
    assert_ne!(PanelAxis::Height, PanelAxis::Width);
}
