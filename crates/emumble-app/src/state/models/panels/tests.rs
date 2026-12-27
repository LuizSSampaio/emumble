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
