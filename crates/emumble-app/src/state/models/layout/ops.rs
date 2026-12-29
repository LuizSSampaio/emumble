//! Layout tree operations: add, remove, move, dock, orientation, split kinds, and tabs.

use super::{
    LAYOUT_ROOT_ID, LAYOUT_WORKSPACE_ID, LayoutNode, LayoutOrientation, LayoutSplit, LayoutState,
    PanelDock, SplitKind, default_layout_root, panel_spec,
};

impl LayoutState {
    pub fn root(&self) -> &LayoutSplit {
        &self.root
    }

    pub fn removed(&self) -> &std::collections::BTreeSet<String> {
        &self.removed
    }

    pub fn contains_panel(&self, panel_id: &str) -> bool {
        self.root.contains_panel(panel_id)
    }

    pub fn is_removed(&self, panel_id: &str) -> bool {
        self.removed.contains(panel_id)
    }

    pub fn split(&self, split_id: &str) -> Option<&LayoutSplit> {
        self.root.find_split(split_id)
    }

    pub fn panel_ids(&self) -> Vec<String> {
        self.root.panel_ids()
    }

    /// Resolves option-controlled panels that are enabled in settings into a render tree.
    pub fn resolved_root(&self, optional: &[(&str, bool)]) -> LayoutSplit {
        let mut root = self.root.clone();
        for &(panel_id, enabled) in optional {
            if enabled && !self.removed.contains(panel_id) && !root.contains_panel(panel_id) {
                let target_id = if root.find_split(LAYOUT_WORKSPACE_ID).is_some() {
                    LAYOUT_WORKSPACE_ID
                } else {
                    LAYOUT_ROOT_ID
                };
                if let Some(target) = root.find_split_mut(target_id) {
                    target.children.push(LayoutNode::Panel(panel_id.to_owned()));
                }
            }
        }
        root
    }

    /// Adds a panel to `target_split` (defaults to the workspace) at `index`.
    pub fn add_panel(
        &mut self,
        panel_id: &str,
        target_split: Option<&str>,
        index: Option<usize>,
    ) -> bool {
        if panel_id.trim().is_empty() || self.root.contains_panel(panel_id) {
            return false;
        }
        let target_id = self.target_split_id(target_split);
        let Some(target) = self.root.find_split_mut(&target_id) else {
            return false;
        };
        let at = index
            .unwrap_or(target.children.len())
            .min(target.children.len());
        target
            .children
            .insert(at, LayoutNode::Panel(panel_id.to_owned()));
        self.removed.remove(panel_id);
        true
    }

    /// Removes a panel from the tree and hides option-added panels until re-added.
    pub fn remove_panel(&mut self, panel_id: &str) -> bool {
        if panel_id.trim().is_empty() {
            return false;
        }
        if take_panel(&mut self.root, panel_id).is_some() {
            self.removed.insert(panel_id.to_owned());
            return true;
        }
        if panel_spec(panel_id).is_some() {
            return self.removed.insert(panel_id.to_owned());
        }
        false
    }

    /// Moves `panel_id` into `target_split` at final `index`.
    pub fn move_panel(&mut self, panel_id: &str, target_split: Option<&str>, index: usize) -> bool {
        if !self.root.contains_panel(panel_id) {
            return false;
        }
        let target_id = self.target_split_id(target_split);
        if self.root.find_split(&target_id).is_none() {
            return false;
        }
        let before = self.root.clone();
        let Some(node) = take_panel(&mut self.root, panel_id) else {
            return false;
        };
        let Some(target) = self.root.find_split_mut(&target_id) else {
            self.root = before;
            return false;
        };
        let at = index.min(target.children.len());
        target.children.insert(at, node);
        self.root != before
    }

    /// Swaps the positions of two panels anywhere in the layout tree.
    pub fn swap_panels(&mut self, first: &str, second: &str) -> bool {
        if first == second {
            return false;
        }
        let (Some(path_a), Some(path_b)) = (
            panel_path(&self.root, first),
            panel_path(&self.root, second),
        ) else {
            return false;
        };
        if path_a == path_b {
            return false;
        }
        let (Some(node_a), Some(node_b)) = (
            node_at(&self.root, &path_a).cloned(),
            node_at(&self.root, &path_b).cloned(),
        ) else {
            return false;
        };
        if let Some(target) = node_at_mut(&mut self.root, &path_a) {
            *target = node_b;
        }
        if let Some(target) = node_at_mut(&mut self.root, &path_b) {
            *target = node_a;
        }
        true
    }

    /// Moves a panel to the requested root edge and flips the root orientation to match.
    pub fn dock_panel(&mut self, panel_id: &str, dock: PanelDock) -> bool {
        if !self.root.contains_panel(panel_id) {
            return false;
        }
        let before = self.root.clone();
        let index = if dock.inserts_at_start() {
            0
        } else {
            self.root.children.len()
        };
        self.move_panel(panel_id, Some(LAYOUT_ROOT_ID), index);
        self.root.orientation = dock.orientation();
        self.root != before
    }

    pub fn set_split_orientation(
        &mut self,
        split_id: &str,
        orientation: LayoutOrientation,
    ) -> bool {
        let Some(split) = self.root.find_split_mut(split_id) else {
            return false;
        };
        if split.orientation == orientation {
            return false;
        }
        split.orientation = orientation;
        true
    }

    pub fn set_split_kind(&mut self, split_id: &str, kind: SplitKind) -> bool {
        let Some(split) = self.root.find_split_mut(split_id) else {
            return false;
        };
        if split.kind == kind {
            return false;
        }
        split.kind = kind;
        true
    }

    pub fn select_split_tab(&mut self, split_id: &str, index: usize) -> bool {
        let Some(split) = self.root.find_split_mut(split_id) else {
            return false;
        };
        if index >= split.children.len() || split.active_tab == index {
            return false;
        }
        split.active_tab = index;
        true
    }

    /// Restores the default layout tree and clears removal overrides.
    pub fn reset(&mut self) -> bool {
        let next = default_layout_root();
        if self.root == next && self.removed.is_empty() {
            return false;
        }
        self.root = next;
        self.removed.clear();
        true
    }

    fn target_split_id(&self, requested: Option<&str>) -> String {
        requested.map_or_else(
            || {
                if self.root.find_split(LAYOUT_WORKSPACE_ID).is_some() {
                    LAYOUT_WORKSPACE_ID.to_owned()
                } else {
                    self.root.id.clone()
                }
            },
            str::to_owned,
        )
    }
}

fn take_panel(split: &mut LayoutSplit, panel_id: &str) -> Option<LayoutNode> {
    if let Some(index) = split
        .children
        .iter()
        .position(|child| matches!(child, LayoutNode::Panel(id) if id == panel_id))
    {
        let node = split.children.remove(index);
        clamp_active_tab(split);
        return Some(node);
    }
    for child in &mut split.children {
        if let LayoutNode::Split(nested) = child
            && let Some(node) = take_panel(nested, panel_id)
        {
            return Some(node);
        }
    }
    None
}

fn clamp_active_tab(split: &mut LayoutSplit) {
    if split.active_tab >= split.children.len() {
        split.active_tab = split.children.len().saturating_sub(1);
    }
}

fn panel_path(split: &LayoutSplit, panel_id: &str) -> Option<Vec<usize>> {
    for (index, child) in split.children.iter().enumerate() {
        match child {
            LayoutNode::Panel(id) if id == panel_id => return Some(vec![index]),
            LayoutNode::Split(nested) => {
                if let Some(mut path) = panel_path(nested, panel_id) {
                    let mut full = vec![index];
                    full.append(&mut path);
                    return Some(full);
                }
            }
            LayoutNode::Panel(_) => {}
        }
    }
    None
}

fn node_at<'a>(split: &'a LayoutSplit, path: &[usize]) -> Option<&'a LayoutNode> {
    let (&first, rest) = path.split_first()?;
    let child = split.children.get(first)?;
    if rest.is_empty() {
        Some(child)
    } else {
        node_at(child.as_split()?, rest)
    }
}

fn node_at_mut<'a>(split: &'a mut LayoutSplit, path: &[usize]) -> Option<&'a mut LayoutNode> {
    let (&first, rest) = path.split_first()?;
    let child = split.children.get_mut(first)?;
    if rest.is_empty() {
        Some(child)
    } else {
        node_at_mut(child.as_split_mut()?, rest)
    }
}
