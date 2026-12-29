use super::*;
use crate::state::PanelAxis;

fn ids_in(split: &LayoutSplit) -> Vec<String> {
    split.panel_ids()
}

#[test]
fn default_layout_has_sidebar_left_and_workspace_column() {
    let state = LayoutState::default();
    let root = state.root();
    assert_eq!(root.id, LAYOUT_ROOT_ID);
    assert_eq!(root.orientation, LayoutOrientation::Horizontal);
    assert_eq!(root.kind, SplitKind::Split);
    assert_eq!(root.children.len(), 2);
    let workspace = root.find_split(LAYOUT_WORKSPACE_ID).expect("workspace");
    assert_eq!(workspace.orientation, LayoutOrientation::Vertical);
    assert_eq!(
        ids_in(root),
        vec!["channel-tree-sidebar", "video-stage", "chat-panel"]
    );
    assert!(state.contains_panel("video-stage"));
    assert!(!state.contains_panel("audio-panel-card"));
}

#[test]
fn optional_panels_resolve_in_workspace_order_unless_removed() {
    let mut state = LayoutState::default();
    let resolved = state.resolved_root(&[
        ("audio-panel-card", true),
        ("mumble-summary-card", true),
        ("vdo-summary-card", true),
    ]);
    assert_eq!(
        ids_in(&resolved),
        vec![
            "channel-tree-sidebar",
            "video-stage",
            "chat-panel",
            "audio-panel-card",
            "mumble-summary-card",
            "vdo-summary-card",
        ]
    );
    assert!(state.remove_panel("audio-panel-card"));
    let resolved = state.resolved_root(&[("audio-panel-card", true)]);
    assert!(!resolved.contains_panel("audio-panel-card"));
    assert!(!state.remove_panel("audio-panel-card"));
}

#[test]
fn add_panel_inserts_at_requested_split_and_index_and_clears_removed() {
    let mut state = LayoutState::default();
    state.remove_panel("chat-panel");
    assert!(state.is_removed("chat-panel"));
    assert!(state.add_panel("chat-panel", Some(LAYOUT_WORKSPACE_ID), Some(0)));
    assert!(!state.is_removed("chat-panel"));
    let workspace = state.split(LAYOUT_WORKSPACE_ID).unwrap();
    assert_eq!(ids_in(workspace), vec!["chat-panel", "video-stage"]);
    assert!(!state.add_panel("chat-panel", None, None));
    assert!(state.add_panel("audio-panel-card", None, None));
    assert_eq!(
        ids_in(state.split(LAYOUT_WORKSPACE_ID).unwrap()),
        vec!["chat-panel", "video-stage", "audio-panel-card"]
    );
    assert!(state.add_panel("brand-new-panel", Some(LAYOUT_ROOT_ID), Some(0)));
    assert_eq!(state.root().children[0].id(), "brand-new-panel");
    assert!(!state.add_panel("x", Some("missing-split"), None));
    assert!(!state.add_panel("   ", None, None));
}

#[test]
fn remove_panel_clamps_active_tab_and_does_not_remove_unknown_ids() {
    let mut state = LayoutState::default();
    state.set_split_kind(LAYOUT_WORKSPACE_ID, SplitKind::Tabs);
    state.select_split_tab(LAYOUT_WORKSPACE_ID, 1);
    assert!(state.remove_panel("chat-panel"));
    let workspace = state.split(LAYOUT_WORKSPACE_ID).unwrap();
    assert_eq!(workspace.active_tab, 0);
    assert_eq!(ids_in(workspace), vec!["video-stage"]);
    assert!(!state.remove_panel("does-not-exist"));
    assert!(!state.contains_panel("chat-panel"));
    assert!(state.add_panel("chat-panel", None, None));
}

#[test]
fn move_panel_reorders_within_split_and_relocates_across_splits() {
    let mut state = LayoutState::default();
    assert!(state.move_panel("video-stage", Some(LAYOUT_WORKSPACE_ID), 1));
    assert_eq!(
        ids_in(state.split(LAYOUT_WORKSPACE_ID).unwrap()),
        vec!["chat-panel", "video-stage"]
    );
    assert!(!state.move_panel("video-stage", Some(LAYOUT_WORKSPACE_ID), 1));
    assert!(state.move_panel("chat-panel", Some(LAYOUT_ROOT_ID), 0));
    assert_eq!(state.root().children[0].id(), "chat-panel");
    assert_eq!(
        ids_in(state.split(LAYOUT_WORKSPACE_ID).unwrap()),
        vec!["video-stage"]
    );
    assert!(state.move_panel("chat-panel", Some(LAYOUT_WORKSPACE_ID), 1));
    assert_eq!(
        ids_in(state.split(LAYOUT_WORKSPACE_ID).unwrap()),
        vec!["video-stage", "chat-panel"]
    );
    assert!(!state.move_panel("missing", None, 0));
    assert!(!state.move_panel("video-stage", Some("missing"), 0));
}

#[test]
fn swap_panels_exchanges_positions_across_splits() {
    let mut state = LayoutState::default();
    assert!(state.swap_panels("channel-tree-sidebar", "chat-panel"));
    assert_eq!(state.root().children[0].id(), "chat-panel");
    assert_eq!(
        ids_in(state.split(LAYOUT_WORKSPACE_ID).unwrap()),
        vec!["video-stage", "channel-tree-sidebar"]
    );
    assert!(!state.swap_panels("chat-panel", "chat-panel"));
    assert!(!state.swap_panels("chat-panel", "missing"));
}

#[test]
fn docking_moves_panel_to_edge_and_switches_root_orientation() {
    let mut state = LayoutState::default();
    assert!(state.dock_panel("channel-tree-sidebar", PanelDock::Right));
    assert_eq!(state.root().orientation, LayoutOrientation::Horizontal);
    let root = state.root();
    assert_eq!(
        root.children
            .iter()
            .map(|child| child.id().to_owned())
            .collect::<Vec<_>>(),
        vec!["workspace", "channel-tree-sidebar"]
    );
    assert!(state.dock_panel("chat-panel", PanelDock::Top));
    assert_eq!(state.root().orientation, LayoutOrientation::Vertical);
    assert_eq!(state.root().children[0].id(), "chat-panel");
    assert!(state.dock_panel("chat-panel", PanelDock::Bottom));
    assert_eq!(state.root().orientation, LayoutOrientation::Vertical);
    assert_eq!(
        state.root().children.last().map(LayoutNode::id),
        Some("chat-panel")
    );
    assert!(!state.dock_panel("missing", PanelDock::Left));
}

#[test]
fn split_orientation_and_kind_can_change_and_reject_noops() {
    let mut state = LayoutState::default();
    assert!(state.set_split_orientation(LAYOUT_WORKSPACE_ID, LayoutOrientation::Horizontal));
    assert_eq!(
        state.split(LAYOUT_WORKSPACE_ID).unwrap().orientation,
        LayoutOrientation::Horizontal
    );
    assert!(!state.set_split_orientation(LAYOUT_WORKSPACE_ID, LayoutOrientation::Horizontal));
    assert!(!state.set_split_orientation("missing", LayoutOrientation::Horizontal));

    assert!(state.set_split_kind(LAYOUT_ROOT_ID, SplitKind::Tabs));
    assert_eq!(state.root().kind, SplitKind::Tabs);
    assert!(!state.set_split_kind(LAYOUT_ROOT_ID, SplitKind::Tabs));
    assert!(!state.set_split_kind("missing", SplitKind::Tabs));
}

#[test]
fn tab_selection_tracks_active_child_and_rejects_out_of_range() {
    let mut state = LayoutState::default();
    state.set_split_kind(LAYOUT_WORKSPACE_ID, SplitKind::Tabs);
    assert!(state.select_split_tab(LAYOUT_WORKSPACE_ID, 1));
    assert_eq!(state.split(LAYOUT_WORKSPACE_ID).unwrap().active_tab, 1);
    assert!(!state.select_split_tab(LAYOUT_WORKSPACE_ID, 1));
    assert!(!state.select_split_tab(LAYOUT_WORKSPACE_ID, 9));
    assert!(!state.select_split_tab("missing", 0));
}

#[test]
fn reset_restores_default_layout_and_clears_removals() {
    let mut state = LayoutState::default();
    assert!(!state.reset());
    state.dock_panel("chat-panel", PanelDock::Right);
    state.set_split_kind(LAYOUT_ROOT_ID, SplitKind::Tabs);
    state.remove_panel("video-stage");
    assert!(state.reset());
    assert_eq!(state.root(), &default_layout_root());
    assert!(state.removed().is_empty());
    assert!(!state.reset());
}

#[test]
fn catalog_labels_and_orientation_helpers_are_stable() {
    assert_eq!(
        LayoutOrientation::Horizontal.flipped(),
        LayoutOrientation::Vertical
    );
    assert_eq!(LayoutOrientation::Vertical.axis(), PanelAxis::Height);
    assert_eq!(SplitKind::Tabs.key(), "tabs");
    assert_eq!(PanelDock::Top.orientation(), LayoutOrientation::Vertical);
    assert_eq!(panel_label("chat-panel"), "Chat");
    assert_eq!(panel_label("custom"), "custom");
    assert!(panel_spec("video-stage").is_some());
    assert_eq!(LAYOUT_PANEL_CATALOG.len(), 6);
}
