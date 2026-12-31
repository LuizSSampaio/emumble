use std::f32::consts::FRAC_PI_2;

use super::*;

fn viewer() -> ChatImageViewerState {
    ChatImageViewerState::open(
        "data:image/png;base64,AAAA",
        Some("bob".to_owned()),
        "chat-image-0-0",
    )
}

#[test]
fn open_starts_at_default_zoom_rotation_pan_and_viewport() {
    let state = viewer();
    assert_eq!(state.zoom(), DEFAULT_IMAGE_VIEWER_ZOOM);
    assert_eq!(state.zoom_percent(), 100);
    assert!(state.can_zoom_in());
    assert!(state.can_zoom_out());
    assert_eq!(state.rotation_quarters(), 0);
    assert_eq!(state.rotation_degrees(), 0);
    assert_eq!(state.rotation_radians(), 0.0);
    assert!(!state.is_quarter_turned());
    assert_eq!(state.pan(), [0.0, 0.0]);
    assert_eq!(state.viewport_size(), DEFAULT_VIEWER_VIEWPORT);
}

#[test]
fn zoom_steps_factors_and_bounds_behave_consistently() {
    let mut state = viewer();
    assert!(state.zoom_in());
    assert_eq!(state.zoom_percent(), 125);
    assert!(state.zoom_out());
    assert_eq!(state.zoom_percent(), 100);

    for _ in 0..40 {
        state.zoom_in();
    }
    assert_eq!(state.zoom(), MAX_IMAGE_VIEWER_ZOOM);
    assert!(!state.can_zoom_in());
    assert!(!state.zoom_in());

    for _ in 0..40 {
        state.zoom_out();
    }
    assert_eq!(state.zoom(), MIN_IMAGE_VIEWER_ZOOM);
    assert!(!state.can_zoom_out());
    assert!(!state.zoom_out());

    assert!(!state.zoom_by_factor(0.0));
    assert!(!state.zoom_by_factor(-2.0));
    assert!(!state.zoom_by_factor(f32::NAN));
    assert!(!state.zoom_by_factor(f32::INFINITY));
    assert!(state.zoom_by_factor(4.0));
    assert_eq!(state.zoom_percent(), 100);
    assert!(state.zoom_by_factor(1.0e9));
    assert_eq!(state.zoom(), MAX_IMAGE_VIEWER_ZOOM);
}

#[test]
fn double_click_zoom_toggles_and_reset_zoom_preserves_rotation() {
    let mut state = viewer();
    assert!(state.rotate_clockwise());
    assert!(state.toggle_double_click_zoom());
    assert_eq!(state.zoom(), IMAGE_VIEWER_DOUBLE_CLICK_ZOOM);
    assert!(state.set_pan(120.0, -80.0));

    assert!(state.reset_zoom());
    assert_eq!(state.zoom(), DEFAULT_IMAGE_VIEWER_ZOOM);
    assert_eq!(state.pan(), [0.0, 0.0]);
    assert_eq!(state.rotation_degrees(), 90);

    assert!(state.toggle_double_click_zoom());
    assert_eq!(state.zoom(), IMAGE_VIEWER_DOUBLE_CLICK_ZOOM);
    assert!(state.toggle_double_click_zoom());
    assert_eq!(state.zoom(), DEFAULT_IMAGE_VIEWER_ZOOM);
}

#[test]
fn rotation_tracks_unwrapped_quarter_turns_and_gestures() {
    let mut state = viewer();
    for step in 1..=5 {
        assert!(state.rotate_clockwise());
        assert_eq!(state.rotation_quarters(), step);
        assert_eq!(state.rotation_radians(), step as f32 * FRAC_PI_2);
    }
    assert_eq!(state.rotation_degrees(), 90);
    assert!(state.is_quarter_turned());

    assert!(state.rotate_counter_clockwise());
    assert_eq!(state.rotation_quarters(), 4);
    assert_eq!(state.rotation_degrees(), 0);
    assert!(!state.is_quarter_turned());

    // Positive RotateEvent degrees are counter-clockwise.
    assert!(!state.apply_rotate_gesture(0.0, false));
    assert!(state.apply_rotate_gesture(30.0, false));
    assert_eq!(state.rotation_quarters(), 4);
    assert!(state.apply_rotate_gesture(20.0, false));
    assert_eq!(state.rotation_quarters(), 3);
    assert_eq!(state.rotation_degrees(), 270);
    assert!(state.apply_rotate_gesture(10.0, true));
    assert_eq!(state.rotation_quarters(), 3);

    // Negative RotateEvent degrees are clockwise.
    assert!(state.apply_rotate_gesture(-100.0, true));
    assert_eq!(state.rotation_quarters(), 4);
    assert_eq!(state.rotation_degrees(), 0);
}

#[test]
fn pan_clamps_to_zoom_excess_and_recenters_when_zooming_out() {
    let mut state = viewer();
    assert!(state.set_viewport(400.0, 200.0));
    assert!(!state.set_pan(50.0, 50.0));
    assert_eq!(state.pan(), [0.0, 0.0]);
    assert!(!state.set_pan(f32::NAN, 10.0));
    assert!(!state.pan_by(f32::INFINITY, 0.0));

    assert!(state.toggle_double_click_zoom()); // 2.0x => max pan = [200, 100]
    assert!(state.set_pan(500.0, -300.0));
    assert_eq!(state.pan(), [200.0, -100.0]);
    assert!(state.pan_by(-50.0, 25.0));
    assert_eq!(state.pan(), [150.0, -75.0]);

    assert!(state.zoom_out()); // 1.75x => max pan = [150, 75]
    assert_eq!(state.pan(), [150.0, -75.0]);
    assert!(state.zoom_out()); // 1.5x => max pan = [100, 50]
    assert_eq!(state.pan(), [100.0, -50.0]);

    assert!(!state.set_viewport(0.0, 100.0));
    assert!(!state.set_viewport(f32::NAN, 100.0));
}

#[test]
fn fitted_image_size_accounts_for_quarter_turn_orientation_and_pending_decode() {
    let mut state = viewer();
    assert!(state.set_viewport(432.0, 232.0)); // avail = 400 x 200

    assert_eq!(state.fitted_image_size(Some([800, 200])), [400.0, 100.0]);
    assert_eq!(state.fitted_image_size(Some([200, 800])), [50.0, 200.0]);
    assert_eq!(state.fitted_image_size(Some([100, 100])), [200.0, 200.0]);
    assert_eq!(state.fitted_image_size(None), [200.0, 200.0]);

    state.rotate_clockwise();
    // Landscape 800x200 rotated 90° becomes 200x800 tall, so height limits scale to 0.25.
    assert_eq!(state.fitted_image_size(Some([800, 200])), [200.0, 50.0]);
    // Portrait 200x800 rotated 90° becomes 800x200 wide, so width limits scale to 0.5.
    assert_eq!(state.fitted_image_size(Some([200, 800])), [100.0, 400.0]);
}

#[test]
fn reset_view_clears_zoom_rotation_pan_and_gesture_accumulator() {
    let mut state = viewer();
    assert!(!state.reset_view());
    state.toggle_double_click_zoom();
    state.rotate_clockwise();
    state.set_pan(100.0, 50.0);
    state.apply_rotate_gesture(20.0, false);

    assert!(state.reset_view());
    assert_eq!(state.zoom(), DEFAULT_IMAGE_VIEWER_ZOOM);
    assert_eq!(state.rotation_quarters(), 0);
    assert_eq!(state.pan(), [0.0, 0.0]);
    assert!(!state.reset_view());
}
