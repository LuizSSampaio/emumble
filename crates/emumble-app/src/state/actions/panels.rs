//! Generic panel resize actions shared by every UI panel.

use super::{AppState, UiAction};

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::ResizePanel { panel_id, size } => state.resize_panel(&panel_id, size),
        UiAction::ResizePanelBy { panel_id, delta } => state.resize_panel_by(&panel_id, delta),
        UiAction::ResetPanelSize(panel_id) => state.reset_panel_size(&panel_id),
        _ => unreachable!("non-panel action routed to actions::panels"),
    }
}

#[cfg(test)]
#[path = "panels/tests.rs"]
mod tests;
