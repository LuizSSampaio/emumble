use super::*;
use crate::state::{DEFAULT_PANEL_SIZE, MAX_PANEL_SIZE, MIN_PANEL_SIZE};

#[test]
fn resize_actions_work_for_known_and_brand_new_panels() {
    let mut state = AppState::default();
    assert!(state.dispatch(UiAction::ResizePanel {
        panel_id: "new-panel".to_owned(),
        size: 333.0,
    }));
    assert_eq!(state.panel_size("new-panel"), 333.0);
    assert!(state.is_panel_resizable("new-panel"));

    assert!(!state.dispatch(UiAction::ResizePanel {
        panel_id: "new-panel".to_owned(),
        size: 333.0,
    }));
    assert!(state.dispatch(UiAction::ResizePanelBy {
        panel_id: "new-panel".to_owned(),
        delta: -13.0,
    }));
    assert_eq!(state.panel_size("new-panel"), 320.0);

    assert!(state.dispatch(UiAction::ResetPanelSize("new-panel".to_owned())));
    assert_eq!(state.panel_size("new-panel"), DEFAULT_PANEL_SIZE);
    assert!(!state.dispatch(UiAction::ResetPanelSize("new-panel".to_owned())));
}

#[test]
fn resize_actions_clamp_and_reject_invalid_noops() {
    let mut state = AppState::default();
    state.dispatch(UiAction::ResizePanel {
        panel_id: "panel".to_owned(),
        size: MIN_PANEL_SIZE - 100.0,
    });
    assert_eq!(state.panel_size("panel"), MIN_PANEL_SIZE);

    state.dispatch(UiAction::ResizePanel {
        panel_id: "panel".to_owned(),
        size: MAX_PANEL_SIZE + 100.0,
    });
    assert_eq!(state.panel_size("panel"), MAX_PANEL_SIZE);

    assert!(!state.dispatch(UiAction::ResizePanelBy {
        panel_id: "panel".to_owned(),
        delta: 0.0,
    }));
    assert!(!state.dispatch(UiAction::ResizePanelBy {
        panel_id: "panel".to_owned(),
        delta: f32::NAN,
    }));
    assert_eq!(state.panel_size("panel"), MAX_PANEL_SIZE);
}

#[test]
fn multiple_panels_resize_independently() {
    let mut state = AppState::default();
    state.dispatch(UiAction::ResizePanel {
        panel_id: "channel-tree-sidebar".to_owned(),
        size: 320.0,
    });
    state.dispatch(UiAction::ResizePanel {
        panel_id: "video-stage".to_owned(),
        size: 180.0,
    });
    assert_eq!(state.panel_size("channel-tree-sidebar"), 320.0);
    assert_eq!(state.panel_size("video-stage"), 180.0);
    state.dispatch(UiAction::ResetPanelSize("channel-tree-sidebar".to_owned()));
    assert_eq!(state.panel_size("channel-tree-sidebar"), DEFAULT_PANEL_SIZE);
    assert_eq!(state.panel_size("video-stage"), 180.0);
}
