//! Layout tree nodes, default arrangement, and root state container.

use std::collections::BTreeSet;

use super::{LAYOUT_ROOT_ID, LAYOUT_WORKSPACE_ID, LayoutOrientation, SplitKind};

/// A node in the layout tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutNode {
    Panel(String),
    Split(LayoutSplit),
}

impl LayoutNode {
    pub fn id(&self) -> &str {
        match self {
            Self::Panel(id) => id,
            Self::Split(split) => &split.id,
        }
    }

    pub fn as_split(&self) -> Option<&LayoutSplit> {
        match self {
            Self::Split(split) => Some(split),
            Self::Panel(_) => None,
        }
    }

    pub fn as_split_mut(&mut self) -> Option<&mut LayoutSplit> {
        match self {
            Self::Split(split) => Some(split),
            Self::Panel(_) => None,
        }
    }
}

/// A split container with panel or nested split children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutSplit {
    pub id: String,
    pub orientation: LayoutOrientation,
    pub kind: SplitKind,
    pub children: Vec<LayoutNode>,
    pub active_tab: usize,
}

impl LayoutSplit {
    pub fn new(
        id: impl Into<String>,
        orientation: LayoutOrientation,
        children: Vec<LayoutNode>,
    ) -> Self {
        Self {
            id: id.into(),
            orientation,
            kind: SplitKind::Split,
            children,
            active_tab: 0,
        }
    }

    pub fn contains_panel(&self, panel_id: &str) -> bool {
        self.children.iter().any(|child| match child {
            LayoutNode::Panel(id) => id == panel_id,
            LayoutNode::Split(split) => split.contains_panel(panel_id),
        })
    }

    pub fn find_split(&self, split_id: &str) -> Option<&LayoutSplit> {
        if self.id == split_id {
            return Some(self);
        }
        self.children
            .iter()
            .find_map(|child| child.as_split()?.find_split(split_id))
    }

    pub fn find_split_mut(&mut self, split_id: &str) -> Option<&mut LayoutSplit> {
        if self.id == split_id {
            return Some(self);
        }
        self.children
            .iter_mut()
            .find_map(|child| child.as_split_mut()?.find_split_mut(split_id))
    }

    /// Returns `(parent_split_id, index, sibling_count)` for `panel_id`.
    pub fn panel_location(&self, panel_id: &str) -> Option<(&str, usize, usize)> {
        for (index, child) in self.children.iter().enumerate() {
            match child {
                LayoutNode::Panel(id) if id == panel_id => {
                    return Some((&self.id, index, self.children.len()));
                }
                LayoutNode::Split(split) => {
                    if let Some(found) = split.panel_location(panel_id) {
                        return Some(found);
                    }
                }
                LayoutNode::Panel(_) => {}
            }
        }
        None
    }

    pub fn panel_ids(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.collect_panels(&mut out);
        out
    }

    fn collect_panels(&self, out: &mut Vec<String>) {
        for child in &self.children {
            match child {
                LayoutNode::Panel(id) => out.push(id.clone()),
                LayoutNode::Split(split) => split.collect_panels(out),
            }
        }
    }
}

/// Default layout: fixed sidebar on the left and the workspace column on the right.
pub fn default_layout_root() -> LayoutSplit {
    LayoutSplit::new(
        LAYOUT_ROOT_ID,
        LayoutOrientation::Horizontal,
        vec![
            LayoutNode::Panel("channel-tree-sidebar".to_owned()),
            LayoutNode::Split(LayoutSplit::new(
                LAYOUT_WORKSPACE_ID,
                LayoutOrientation::Vertical,
                vec![
                    LayoutNode::Panel("video-stage".to_owned()),
                    LayoutNode::Panel("chat-panel".to_owned()),
                ],
            )),
        ],
    )
}

/// Mutable customizable layout tree stored on [`AppState`](crate::state::AppState).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutState {
    pub(super) root: LayoutSplit,
    pub(super) removed: BTreeSet<String>,
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            root: default_layout_root(),
            removed: BTreeSet::new(),
        }
    }
}
