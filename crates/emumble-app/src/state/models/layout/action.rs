//! Layout mutation actions dispatched from the UI.

use super::{LayoutOrientation, PanelDock, SplitKind};

/// Every layout mutation that can be dispatched from the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutAction {
    MovePanel {
        panel_id: String,
        target_split: Option<String>,
        index: usize,
    },
    DockPanel {
        panel_id: String,
        dock: PanelDock,
    },
    SwapPanels {
        first: String,
        second: String,
    },
    SetSplitOrientation {
        split_id: String,
        orientation: LayoutOrientation,
    },
    SetSplitKind {
        split_id: String,
        kind: SplitKind,
    },
    SelectSplitTab {
        split_id: String,
        index: usize,
    },
    RemovePanel {
        panel_id: String,
    },
    AddPanel {
        panel_id: String,
        target_split: Option<String>,
        index: Option<usize>,
    },
    ResetLayout,
}
