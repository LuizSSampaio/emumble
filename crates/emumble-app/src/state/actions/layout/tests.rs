use super::*;
use crate::state::{
    LAYOUT_ROOT_ID, LAYOUT_WORKSPACE_ID, LayoutAction, LayoutOrientation, PanelDock, SplitKind,
};

#[test]
fn layout_actions_move_swap_and_dock_panels() {
    let mut state = AppState::default();
    assert!(state.dispatch(UiAction::Layout(LayoutAction::MovePanel {
        panel_id: "video-stage".to_owned(),
        target_split: Some(LAYOUT_WORKSPACE_ID.to_owned()),
        index: 1,
    })));
    assert_eq!(
        state.layout.split(LAYOUT_WORKSPACE_ID).unwrap().panel_ids(),
        vec!["chat-panel", "video-stage"]
    );
    assert!(state.dispatch(UiAction::Layout(LayoutAction::SwapPanels {
        first: "channel-tree-sidebar".to_owned(),
        second: "chat-panel".to_owned(),
    })));
    assert_eq!(state.layout.root().children[0].id(), "chat-panel");
    assert!(state.dispatch(UiAction::Layout(LayoutAction::DockPanel {
        panel_id: "channel-tree-sidebar".to_owned(),
        dock: PanelDock::Right,
    })));
    assert_eq!(
        state.layout.root().orientation,
        LayoutOrientation::Horizontal
    );
    assert_eq!(
        state.layout.root().children.last().map(|c| c.id()),
        Some("channel-tree-sidebar")
    );
}

#[test]
fn layout_actions_change_orientation_split_kind_and_tabs() {
    let mut state = AppState::default();
    assert!(
        state.dispatch(UiAction::Layout(LayoutAction::SetSplitOrientation {
            split_id: LAYOUT_WORKSPACE_ID.to_owned(),
            orientation: LayoutOrientation::Horizontal,
        }))
    );
    assert_eq!(
        state.layout.split(LAYOUT_WORKSPACE_ID).unwrap().orientation,
        LayoutOrientation::Horizontal
    );
    assert!(state.dispatch(UiAction::Layout(LayoutAction::SetSplitKind {
        split_id: LAYOUT_WORKSPACE_ID.to_owned(),
        kind: SplitKind::Tabs,
    })));
    assert_eq!(
        state.layout.split(LAYOUT_WORKSPACE_ID).unwrap().kind,
        SplitKind::Tabs
    );
    assert!(
        state.dispatch(UiAction::Layout(LayoutAction::SelectSplitTab {
            split_id: LAYOUT_WORKSPACE_ID.to_owned(),
            index: 1,
        }))
    );
    assert_eq!(
        state.layout.split(LAYOUT_WORKSPACE_ID).unwrap().active_tab,
        1
    );
}

#[test]
fn layout_actions_move_dock_and_swap_settings_enabled_panels() {
    let mut state = AppState::default();
    state.settings.ui.show_audio_voice_panel = true;
    assert!(state.dispatch(UiAction::Layout(LayoutAction::MovePanel {
        panel_id: "audio-panel-card".to_owned(),
        target_split: Some(LAYOUT_WORKSPACE_ID.to_owned()),
        index: 0,
    })));
    assert_eq!(
        state.layout.split(LAYOUT_WORKSPACE_ID).unwrap().panel_ids(),
        vec!["audio-panel-card", "video-stage", "chat-panel"]
    );
    assert!(state.dispatch(UiAction::Layout(LayoutAction::DockPanel {
        panel_id: "audio-panel-card".to_owned(),
        dock: PanelDock::Left,
    })));
    assert_eq!(state.layout.root().children[0].id(), "audio-panel-card");

    let mut swap = AppState::default();
    swap.settings.ui.show_audio_voice_panel = true;
    assert!(swap.dispatch(UiAction::Layout(LayoutAction::SwapPanels {
        first: "audio-panel-card".to_owned(),
        second: "video-stage".to_owned(),
    })));
    let ids = swap.layout.split(LAYOUT_WORKSPACE_ID).unwrap().panel_ids();
    assert_eq!(ids[0], "audio-panel-card");
    assert_eq!(ids[1], "chat-panel");
}

#[test]
fn layout_actions_remove_add_and_reset_panels() {
    let mut state = AppState::default();
    assert!(state.dispatch(UiAction::Layout(LayoutAction::RemovePanel {
        panel_id: "chat-panel".to_owned(),
    })));
    assert!(!state.layout.contains_panel("chat-panel"));
    assert!(state.dispatch(UiAction::Layout(LayoutAction::AddPanel {
        panel_id: "chat-panel".to_owned(),
        target_split: Some(LAYOUT_ROOT_ID.to_owned()),
        index: Some(0),
    })));
    assert_eq!(state.layout.root().children[0].id(), "chat-panel");
    assert!(state.dispatch(UiAction::Layout(LayoutAction::ResetLayout)));
    assert_eq!(state.layout.root().children[0].id(), "channel-tree-sidebar");
    assert!(!state.dispatch(UiAction::Layout(LayoutAction::ResetLayout)));
}
