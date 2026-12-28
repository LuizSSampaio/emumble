use super::*;

#[test]
fn every_panel_is_resizable_by_default_including_new_panels() {
    let layout = PanelLayoutState::default();
    for id in [
        "channel-tree-sidebar",
        "video-stage",
        "chat-panel",
        "brand-new-future-panel",
        "",
    ] {
        assert!(layout.is_resizable(id), "{id} must be resizable by default");
        assert_eq!(layout.size(id), DEFAULT_PANEL_SIZE);
        assert!(!layout.has_custom_size(id));
    }
}

#[test]
fn set_size_clamps_bounds_and_sanitizes_non_finite_values() {
    let mut layout = PanelLayoutState::default();
    assert!(layout.set_size("panel", MIN_PANEL_SIZE - 100.0));
    assert_eq!(layout.size("panel"), MIN_PANEL_SIZE);
    assert!(layout.has_custom_size("panel"));

    assert!(layout.set_size("panel", MAX_PANEL_SIZE + 1000.0));
    assert_eq!(layout.size("panel"), MAX_PANEL_SIZE);

    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        layout.set_size("panel", 320.0);
        assert!(layout.set_size("panel", bad));
        assert_eq!(layout.size("panel"), DEFAULT_PANEL_SIZE);
        assert!(!layout.has_custom_size("panel"));
    }
}

#[test]
fn set_size_is_idempotent_and_default_size_clears_custom_entry() {
    let mut layout = PanelLayoutState::default();
    assert!(!layout.set_size("panel", DEFAULT_PANEL_SIZE));
    assert!(layout.set_size("panel", 320.0));
    assert!(!layout.set_size("panel", 320.0));
    assert!(layout.set_size("panel", DEFAULT_PANEL_SIZE));
    assert!(!layout.set_size("panel", DEFAULT_PANEL_SIZE));
    assert!(!layout.has_custom_size("panel"));
}

#[test]
fn resize_by_and_resize_from_track_absolute_start() {
    let mut layout = PanelLayoutState::default();
    assert!(!layout.resize_by("panel", 0.0));
    assert!(!layout.resize_by("panel", f32::NAN));
    assert!(layout.resize_by("panel", 40.0));
    assert_eq!(layout.size("panel"), DEFAULT_PANEL_SIZE + 40.0);
    assert!(layout.resize_by("panel", -20.0));
    assert_eq!(layout.size("panel"), DEFAULT_PANEL_SIZE + 20.0);

    assert!(layout.resize_from("panel", DEFAULT_PANEL_SIZE + 20.0, 100.0));
    assert_eq!(layout.size("panel"), DEFAULT_PANEL_SIZE + 120.0);
    assert!(layout.resize_from("panel", 300.0, f32::NAN));
    assert_eq!(layout.size("panel"), 300.0);
    assert!(!layout.resize_from("panel", 300.0, f32::NAN));
}

#[test]
fn panels_are_independent_and_reset_is_scoped_or_global() {
    let mut layout = PanelLayoutState::default();
    layout.set_size("sidebar", 300.0);
    layout.set_size("sidebar ", 340.0);
    layout.set_size("stage", 180.0);
    assert_eq!(layout.size("sidebar"), 300.0);
    assert_eq!(layout.size("sidebar "), 340.0);
    assert_eq!(layout.size("stage"), 180.0);
    assert_eq!(layout.sizes().len(), 3);

    assert!(layout.reset("sidebar"));
    assert!(!layout.reset("sidebar"));
    assert_eq!(layout.size("sidebar"), DEFAULT_PANEL_SIZE);
    assert_eq!(layout.size("stage"), 180.0);

    assert!(layout.reset_all());
    assert!(!layout.reset_all());
    assert!(layout.sizes().is_empty());
    assert_eq!(layout.size("stage"), DEFAULT_PANEL_SIZE);
}

#[test]
fn resize_from_clamps_and_handles_default_entries() {
    let mut layout = PanelLayoutState::default();
    assert!(layout.resize_from("new-panel", DEFAULT_PANEL_SIZE, 10_000.0));
    assert_eq!(layout.size("new-panel"), MAX_PANEL_SIZE);
    assert!(layout.resize_from("new-panel", DEFAULT_PANEL_SIZE, -5000.0));
    assert_eq!(layout.size("new-panel"), MIN_PANEL_SIZE);
    assert!(layout.reset("new-panel"));
    assert_eq!(layout.size("new-panel"), DEFAULT_PANEL_SIZE);
}

#[test]
fn handle_keys_are_derived_from_panel_ids() {
    assert_eq!(
        panel_resize_handle_key("chat-panel"),
        "chat-panel-resize-handle"
    );
    assert_eq!(
        panel_resize_handle_key("new-panel"),
        "new-panel-resize-handle"
    );
    assert_eq!(sanitize_panel_size(123.4), 123.0);
}

#[test]
fn panel_group_space_subtracts_one_divisor_between_each_pair() {
    assert_eq!(panel_group_panel_space(200.0, 2), 194.0);
    assert_eq!(panel_group_panel_space(792.0, 3), 780.0);
    assert_eq!(panel_group_panel_space(300.0, 1), 300.0);
    assert_eq!(panel_group_panel_space(0.0, 2), 0.0);
    assert_eq!(panel_group_panel_space(f32::NAN, 2), 0.0);
    assert_eq!(panel_group_panel_space(300.0, 0), 0.0);
}

#[test]
fn group_extent_rounds_and_ignores_invalid_values() {
    let mut layout = PanelLayoutState::default();
    assert_eq!(layout.group_extent("workspace"), None);
    assert!(layout.set_group_extent("workspace", 792.4));
    assert_eq!(layout.group_extent("workspace"), Some(792.0));
    assert!(!layout.set_group_extent("workspace", 792.0));
    assert!(layout.set_group_extent("workspace", 0.0));
    assert_eq!(layout.group_extent("workspace"), None);
    assert!(!layout.set_group_extent("workspace", f32::NAN));
}

#[test]
fn divider_resize_moves_only_neighbors_and_keeps_total_weight_constant() {
    let mut layout = PanelLayoutState::default();
    let ids = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
    layout.set_group_extent("group", 792.0);
    let (start_a, start_b) = (layout.size("a"), layout.size("b"));
    assert!(layout.resize_divider("group", &ids, 0, start_a, start_b, 40.0));
    assert_eq!(layout.size("a"), 300.0);
    assert_eq!(layout.size("b"), 220.0);
    assert_eq!(layout.size("c"), DEFAULT_PANEL_SIZE);
    let total: f32 = ids.iter().map(|id| layout.size(id)).sum();
    assert!((total - 780.0).abs() < 0.01);
}

#[test]
fn divider_resize_uses_pixel_delta_when_extent_differs_from_weights() {
    let mut layout = PanelLayoutState::default();
    let ids = vec!["a".to_owned(), "b".to_owned()];
    let extent = 312.0;
    let panel_space = panel_group_panel_space(extent, 2);
    layout.set_group_extent("group", extent);
    let total: f32 = ids.iter().map(|id| layout.size(id)).sum();
    let before_a = panel_space * layout.size("a") / total;
    let (start_a, start_b) = (layout.size("a"), layout.size("b"));
    assert!(layout.resize_divider("group", &ids, 0, start_a, start_b, 37.0));
    let after_total: f32 = ids.iter().map(|id| layout.size(id)).sum();
    let after_a = panel_space * layout.size("a") / after_total;
    assert!((after_a - before_a - 37.0).abs() < 0.5);
    assert!((after_total - total).abs() < 0.01);
}

#[test]
fn divider_resize_clamps_adjacent_panels_to_minimum_size() {
    let mut layout = PanelLayoutState::default();
    let ids = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
    layout.set_group_extent("group", 792.0);
    let (start_a, start_b) = (layout.size("a"), layout.size("b"));
    assert!(layout.resize_divider("group", &ids, 0, start_a, start_b, 10_000.0));
    assert_eq!(layout.size("a"), 440.0);
    assert_eq!(layout.size("b"), MIN_PANEL_SIZE);
    assert_eq!(layout.size("c"), DEFAULT_PANEL_SIZE);
    let (start_a, start_b) = (layout.size("a"), layout.size("b"));
    assert!(layout.resize_divider("group", &ids, 0, start_a, start_b, -10_000.0));
    assert_eq!(layout.size("a"), MIN_PANEL_SIZE);
    assert_eq!(layout.size("b"), 440.0);
    assert!(!layout.resize_divider("group", &ids, 2, start_a, start_b, 10.0));
    assert!(!layout.resize_divider("group", &ids, 0, start_a, start_b, f32::NAN));
}

#[test]
fn divider_resize_without_extent_still_preserves_pair_sum() {
    let mut layout = PanelLayoutState::default();
    let ids = vec!["a".to_owned(), "b".to_owned()];
    let (start_a, start_b) = (layout.size("a"), layout.size("b"));
    assert!(layout.resize_divider("missing", &ids, 0, start_a, start_b, 25.0));
    assert_eq!(layout.size("a"), start_a + 25.0);
    assert_eq!(layout.size("b"), start_b - 25.0);
}
