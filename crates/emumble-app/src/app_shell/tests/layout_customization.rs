//! Headless tests for customizable layout actions, controls, and rendered geometry.

use emumble_app::state::{
    AppState, LAYOUT_ROOT_ID, LAYOUT_WORKSPACE_ID, LayoutAction, LayoutOrientation, PanelDock,
    SplitKind, UiAction,
};
use rune::Runtime;

use super::helpers::{click_key, element_keys, shell_runtime};

fn layout_action(action: LayoutAction) -> UiAction {
    UiAction::Layout(action)
}

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect
}

fn render_frame(rt: &mut Runtime<AppState>) {
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
}

#[test]
fn moving_panels_reorders_rendered_workspace_geometry() {
    let mut rt = shell_runtime(AppState::default());
    render_frame(&mut rt);
    assert!(rect(&rt, "video-stage")[1] < rect(&rt, "chat-panel")[1]);

    rt.state.dispatch(layout_action(LayoutAction::MovePanel {
        panel_id: "video-stage".to_owned(),
        target_split: Some(LAYOUT_WORKSPACE_ID.to_owned()),
        index: 1,
    }));
    render_frame(&mut rt);
    assert!(rect(&rt, "chat-panel")[1] < rect(&rt, "video-stage")[1]);
    let keys = element_keys(&rt);
    assert!(keys.contains("chat-panel-resize-handle"));
    assert!(!keys.contains("video-stage-resize-handle"));

    rt.state.dispatch(layout_action(LayoutAction::SwapPanels {
        first: "video-stage".to_owned(),
        second: "chat-panel".to_owned(),
    }));
    render_frame(&mut rt);
    assert!(rect(&rt, "video-stage")[1] < rect(&rt, "chat-panel")[1]);
}

#[test]
fn docking_panels_renders_them_on_the_requested_edges() {
    let mut right = shell_runtime(AppState::default());
    right.state.dispatch(layout_action(LayoutAction::DockPanel {
        panel_id: "channel-tree-sidebar".to_owned(),
        dock: PanelDock::Right,
    }));
    render_frame(&mut right);
    assert!(rect(&right, "channel-tree-sidebar")[0] > rect(&right, "workspace")[0]);
    assert_eq!(
        right.state.layout.root().orientation,
        LayoutOrientation::Horizontal
    );

    let mut top = shell_runtime(AppState::default());
    top.state.dispatch(layout_action(LayoutAction::DockPanel {
        panel_id: "channel-tree-sidebar".to_owned(),
        dock: PanelDock::Top,
    }));
    render_frame(&mut top);
    assert!(rect(&top, "channel-tree-sidebar")[1] < rect(&top, "workspace")[1]);
    assert_eq!(
        top.state.layout.root().orientation,
        LayoutOrientation::Vertical
    );

    let mut bottom = shell_runtime(AppState::default());
    bottom
        .state
        .dispatch(layout_action(LayoutAction::DockPanel {
            panel_id: "channel-tree-sidebar".to_owned(),
            dock: PanelDock::Bottom,
        }));
    render_frame(&mut bottom);
    assert!(rect(&bottom, "channel-tree-sidebar")[1] > rect(&bottom, "workspace")[1]);
}

#[test]
fn split_orientation_controls_workspace_axis_in_rendered_view() {
    let mut rt = shell_runtime(AppState::default());
    rt.state
        .dispatch(layout_action(LayoutAction::SetSplitOrientation {
            split_id: LAYOUT_WORKSPACE_ID.to_owned(),
            orientation: LayoutOrientation::Horizontal,
        }));
    render_frame(&mut rt);
    let video = rect(&rt, "video-stage");
    let chat = rect(&rt, "chat-panel");
    assert!(video[0] < chat[0], "video={video:?} chat={chat:?}");
    assert!((video[1] - chat[1]).abs() < 1.0);
    assert!(element_keys(&rt).contains("video-stage-resize-handle"));

    rt.state
        .dispatch(layout_action(LayoutAction::SetSplitOrientation {
            split_id: LAYOUT_ROOT_ID.to_owned(),
            orientation: LayoutOrientation::Vertical,
        }));
    render_frame(&mut rt);
    assert!(rect(&rt, "channel-tree-sidebar")[1] < rect(&rt, "workspace")[1]);
}

#[test]
fn split_kinds_switch_between_split_and_tabs_and_tabs_select_content() {
    let mut rt = shell_runtime(AppState::default());
    rt.state.dispatch(layout_action(LayoutAction::SetSplitKind {
        split_id: LAYOUT_WORKSPACE_ID.to_owned(),
        kind: SplitKind::Tabs,
    }));
    render_frame(&mut rt);
    let keys = element_keys(&rt);
    assert!(keys.contains("workspace-tab-bar"));
    assert!(keys.contains("workspace-tab-video-stage"));
    assert!(keys.contains("workspace-tab-chat-panel"));
    assert!(keys.contains("video-stage"));
    assert!(!keys.contains("chat-panel"));

    click_key(&mut rt, "workspace-tab-chat-panel");
    render_frame(&mut rt);
    let keys = element_keys(&rt);
    assert!(keys.contains("chat-panel"));
    assert!(!keys.contains("video-stage"));

    rt.state.dispatch(layout_action(LayoutAction::SetSplitKind {
        split_id: LAYOUT_WORKSPACE_ID.to_owned(),
        kind: SplitKind::Split,
    }));
    render_frame(&mut rt);
    let keys = element_keys(&rt);
    assert!(keys.contains("chat-panel"));
    assert!(keys.contains("video-stage"));
}

#[test]
fn root_tabs_can_switch_between_sidebar_and_workspace() {
    let mut rt = shell_runtime(AppState::default());
    rt.state.dispatch(layout_action(LayoutAction::SetSplitKind {
        split_id: LAYOUT_ROOT_ID.to_owned(),
        kind: SplitKind::Tabs,
    }));
    render_frame(&mut rt);
    let keys = element_keys(&rt);
    assert!(keys.contains("channel-tree-sidebar"));
    assert!(!keys.contains("workspace"));

    click_key(&mut rt, "main-layout-tab-workspace");
    render_frame(&mut rt);
    let keys = element_keys(&rt);
    assert!(keys.contains("workspace"));
    assert!(!keys.contains("channel-tree-sidebar"));
}

#[test]
fn removing_and_adding_panels_updates_rendered_tree_and_placeholders() {
    let mut rt = shell_runtime(AppState::default());
    rt.state.dispatch(layout_action(LayoutAction::RemovePanel {
        panel_id: "chat-panel".to_owned(),
    }));
    render_frame(&mut rt);
    let keys = element_keys(&rt);
    assert!(!keys.contains("chat-panel"));
    assert!(!keys.contains("chat-panel-resize-handle"));
    assert!(keys.contains("video-stage"));

    rt.state.dispatch(layout_action(LayoutAction::AddPanel {
        panel_id: "audio-panel-card".to_owned(),
        target_split: Some(LAYOUT_WORKSPACE_ID.to_owned()),
        index: None,
    }));
    rt.state.dispatch(layout_action(LayoutAction::AddPanel {
        panel_id: "custom-panel".to_owned(),
        target_split: Some(LAYOUT_WORKSPACE_ID.to_owned()),
        index: Some(0),
    }));
    render_frame(&mut rt);
    let keys = element_keys(&rt);
    assert!(keys.contains("audio-panel-card"));
    assert!(keys.contains("custom-panel"));
    assert!(keys.contains("layout-panel-placeholder-label"));
    assert!(keys.contains("custom-panel-resize-handle"));
}

#[test]
fn removed_settings_enabled_panel_stays_hidden_until_added_explicitly() {
    let mut rt = shell_runtime(AppState::default());
    rt.state.settings.ui.show_audio_voice_panel = true;
    render_frame(&mut rt);
    assert!(element_keys(&rt).contains("audio-panel-card"));

    rt.state.dispatch(layout_action(LayoutAction::RemovePanel {
        panel_id: "audio-panel-card".to_owned(),
    }));
    render_frame(&mut rt);
    assert!(!element_keys(&rt).contains("audio-panel-card"));

    rt.state.dispatch(layout_action(LayoutAction::AddPanel {
        panel_id: "audio-panel-card".to_owned(),
        target_split: None,
        index: None,
    }));
    render_frame(&mut rt);
    assert!(element_keys(&rt).contains("audio-panel-card"));
}

mod settings_ui;
