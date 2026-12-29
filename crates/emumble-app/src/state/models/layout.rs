//! Customizable panel layout tree: docking, orientation, split kinds, and visibility.

mod action;
mod ops;
mod tree;
mod types;

pub use action::LayoutAction;
pub use tree::{LayoutNode, LayoutSplit, LayoutState, default_layout_root};
pub use types::{
    LAYOUT_PANEL_CATALOG, LAYOUT_ROOT_ID, LAYOUT_WORKSPACE_ID, LayoutOrientation, LayoutPanelSpec,
    PanelDock, SplitKind, panel_label, panel_spec,
};

#[cfg(test)]
#[path = "layout/tests.rs"]
mod tests;
