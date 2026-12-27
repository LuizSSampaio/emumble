//! End-to-end UI tests for resizing every rendered panel through its drag handle.

use emumble_app::state::{
    AppState, DEFAULT_PANEL_SIZE, MAX_PANEL_SIZE, MIN_PANEL_SIZE, PanelAxis,
    panel_resize_handle_key,
};
use emumble_core::{ConnectionPhase, NoticeLevel, VdoSignalingStateDto};
use rune::{Env, Runtime};

const LAYOUT_PANELS: [(&str, PanelAxis); 7] = [
    ("channel-tree-sidebar", PanelAxis::Width),
    ("video-stage", PanelAxis::Height),
    ("chat-panel", PanelAxis::Height),
    ("notifications-card", PanelAxis::Height),
    ("audio-panel-card", PanelAxis::Height),
    ("mumble-summary-card", PanelAxis::Height),
    ("vdo-summary-card", PanelAxis::Height),
];

fn populated_state() -> AppState {
    let mut state = populated_session_state();
    state.settings.ui.show_mumble_session_summary = true;
    state.settings.ui.show_audio_voice_panel = true;
    state
}

fn populated_session_state() -> AppState {
    let mut state = AppState {
        connection_phase: ConnectionPhase::Connected,
        vdo_signaling_state: VdoSignalingStateDto::Connected,
        ..AppState::default()
    };
    state.push_notification(NoticeLevel::Info, "panel resize test".to_owned());
    state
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

#[test]
fn every_panel_renders_with_a_resize_handle() {
    let mut rt = runtime(populated_state());
    rt.frame(0.0);
    for (panel_id, _) in LAYOUT_PANELS {
        let handle = panel_resize_handle_key(panel_id);
        assert!(
            element_rect(&rt, panel_id).is_ok(),
            "expected panel {panel_id} to render"
        );
        assert!(
            element_rect(&rt, &handle).is_ok(),
            "expected resize handle {handle} for panel {panel_id}"
        );
        assert!(rt.state.is_panel_resizable(panel_id));
    }
}

#[test]
fn conditional_panels_hidden_by_default_appear_resizable_when_present() {
    let mut rt = runtime(AppState::default());
    rt.frame(0.0);
    for panel_id in ["mumble-summary-card", "vdo-summary-card"] {
        assert!(element_rect(&rt, panel_id).is_err());
        assert!(element_rect(&rt, &panel_resize_handle_key(panel_id)).is_err());
        assert!(rt.state.is_panel_resizable(panel_id));
    }

    let mut populated = runtime(populated_state());
    populated.frame(0.0);
    for panel_id in ["mumble-summary-card", "vdo-summary-card"] {
        assert!(element_rect(&populated, panel_id).is_ok());
        assert!(element_rect(&populated, &panel_resize_handle_key(panel_id)).is_ok());
    }
}

#[test]
fn audio_and_summary_panels_are_hidden_by_default_and_opt_in_from_debug_settings() {
    let mut hidden = runtime(populated_session_state());
    hidden.frame(0.0);
    for panel_id in ["audio-panel-card", "mumble-summary-card"] {
        assert!(element_rect(&hidden, panel_id).is_err());
        assert!(element_rect(&hidden, &panel_resize_handle_key(panel_id)).is_err());
    }

    let mut shown = runtime(populated_state());
    shown.frame(0.0);
    for panel_id in ["audio-panel-card", "mumble-summary-card"] {
        assert!(element_rect(&shown, panel_id).is_ok());
        assert!(element_rect(&shown, &panel_resize_handle_key(panel_id)).is_ok());
    }
}

#[test]
fn dragging_every_panel_handle_resizes_that_panel_on_its_axis() {
    let mut rt = runtime(populated_state());
    rt.frame(0.0);
    for (panel_id, axis) in LAYOUT_PANELS {
        let before = rt.state.panel_size(panel_id);
        let (dx, dy) = match axis {
            PanelAxis::Width => (24.0, 0.0),
            PanelAxis::Height => (0.0, 18.0),
        };
        let handle = panel_resize_handle_key(panel_id);
        drag_handle(&mut rt, &handle, dx, dy);
        let expected = before + dx + dy;
        assert_eq!(
            rt.state.panel_size(panel_id),
            expected,
            "dragging {panel_id}'s handle must resize only it"
        );

        let rect = element_rect(&rt, panel_id).expect("panel should still render");
        match axis {
            PanelAxis::Width => assert_eq!(rect[2], expected),
            PanelAxis::Height => assert_eq!(rect[3], expected),
        }
    }
}

#[test]
fn resize_handles_are_clamped_and_panels_reset_to_default() {
    let sidebar_handle = panel_resize_handle_key("channel-tree-sidebar");

    let mut rt_max = runtime_sized(populated_state(), (5000.0, 4000.0));
    rt_max.frame(0.0);
    drag_handle(&mut rt_max, &sidebar_handle, 4000.0, 0.0);
    assert_eq!(
        rt_max.state.panel_size("channel-tree-sidebar"),
        MAX_PANEL_SIZE
    );
    rt_max.update(|state, _| {
        state.reset_panel_size("channel-tree-sidebar");
    });
    rt_max.settle_all();
    rt_max.frame(0.0);
    let rect = element_rect(&rt_max, "channel-tree-sidebar").expect("sidebar should render");
    assert_eq!(rect[2], DEFAULT_PANEL_SIZE);

    let mut rt_min = runtime(populated_state());
    rt_min.frame(0.0);
    drag_handle(&mut rt_min, &sidebar_handle, -180.0, 0.0);
    assert_eq!(
        rt_min.state.panel_size("channel-tree-sidebar"),
        MIN_PANEL_SIZE
    );
    let rect = element_rect(&rt_min, "channel-tree-sidebar").expect("sidebar should render");
    assert_eq!(rect[2], MIN_PANEL_SIZE);
}

#[test]
fn resize_does_not_break_existing_panel_controls() {
    let mut rt = runtime(AppState::default());
    rt.frame(0.0);
    let handle = panel_resize_handle_key("channel-tree-sidebar");
    drag_handle(&mut rt, &handle, -40.0, 0.0);
    assert_eq!(
        rt.state.panel_size("channel-tree-sidebar"),
        DEFAULT_PANEL_SIZE - 40.0
    );

    rt.click("connect-bookmarks-button");
    assert!(rt.state.bookmarks_open);
}
