//! Actions for the customizable panel layout tree.

use super::super::LayoutAction;
use super::{AppState, UiAction};

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::Layout(action) => apply(state, action),
        _ => unreachable!("non-layout action routed to actions::layout"),
    }
}

fn apply(state: &mut AppState, action: LayoutAction) -> bool {
    match action {
        LayoutAction::MovePanel {
            panel_id,
            target_split,
            index,
        } => {
            materialize(state, &panel_id)
                && state
                    .layout
                    .move_panel(&panel_id, target_split.as_deref(), index)
        }
        LayoutAction::DockPanel { panel_id, dock } => {
            materialize(state, &panel_id) && state.layout.dock_panel(&panel_id, dock)
        }
        LayoutAction::SwapPanels { first, second } => {
            is_visible(state, &first)
                && is_visible(state, &second)
                && materialize(state, &first)
                && materialize(state, &second)
                && state.layout.swap_panels(&first, &second)
        }
        LayoutAction::SetSplitOrientation {
            split_id,
            orientation,
        } => state.layout.set_split_orientation(&split_id, orientation),
        LayoutAction::SetSplitKind { split_id, kind } => {
            state.layout.set_split_kind(&split_id, kind)
        }
        LayoutAction::SelectSplitTab { split_id, index } => {
            state.layout.select_split_tab(&split_id, index)
        }
        LayoutAction::RemovePanel { panel_id } => state.layout.remove_panel(&panel_id),
        LayoutAction::AddPanel {
            panel_id,
            target_split,
            index,
        } => state
            .layout
            .add_panel(&panel_id, target_split.as_deref(), index),
        LayoutAction::ResetLayout => state.layout.reset(),
    }
}

fn is_visible(state: &AppState, panel_id: &str) -> bool {
    state.layout.contains_panel(panel_id) || state.resolved_layout_root().contains_panel(panel_id)
}

fn materialize(state: &mut AppState, panel_id: &str) -> bool {
    if state.layout.contains_panel(panel_id) {
        return true;
    }
    if !state.resolved_layout_root().contains_panel(panel_id) {
        return false;
    }
    state.layout.add_panel(panel_id, None, None)
}

#[cfg(test)]
#[path = "layout/tests.rs"]
mod tests;
