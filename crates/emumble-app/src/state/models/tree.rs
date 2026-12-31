use std::collections::BTreeSet;

const DEFAULT_USER_GAIN_MILLIS: u16 = 1_000;

/// Expand/collapse, selection, and context-menu state for the channel/user tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelTreeState {
    pub expanded: BTreeSet<u32>,
    pub selected_channel: Option<u32>,
    pub active_channel: Option<u32>,
    pub info_channel: Option<u32>,
    pub context_menu: Option<ContextMenuState>,
}

impl ChannelTreeState {
    pub fn is_expanded(&self, channel_id: u32) -> bool {
        self.expanded.contains(&channel_id)
    }

    pub fn set_expanded(&mut self, channel_id: u32, expanded: bool) -> bool {
        if expanded {
            self.expanded.insert(channel_id)
        } else {
            self.expanded.remove(&channel_id)
        }
    }

    pub fn toggle_expanded(&mut self, channel_id: u32) -> bool {
        let expanded = !self.is_expanded(channel_id);
        self.set_expanded(channel_id, expanded);
        expanded
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextTarget {
    User(u32),
    Channel(u32),
    ChannelTree,
}

/// Open right-click context menu target and pointer anchor in window points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContextMenuState {
    pub target: ContextTarget,
    pub position: [f32; 2],
}

impl ContextMenuState {
    pub fn new(target: ContextTarget, position: [f32; 2]) -> Self {
        Self {
            target,
            position: [finite_position(position[0]), finite_position(position[1])],
        }
    }
}

impl Eq for ContextMenuState {}

fn finite_position(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// Per-user local volume and mute state mirrored from UI actions/mixer telemetry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalUserControl {
    pub gain_millis: u16,
    pub muted: bool,
}

impl Default for LocalUserControl {
    fn default() -> Self {
        Self {
            gain_millis: DEFAULT_USER_GAIN_MILLIS,
            muted: false,
        }
    }
}
