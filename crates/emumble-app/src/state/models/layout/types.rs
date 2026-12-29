//! Layout types, panel catalog, orientation, split kinds, and docking edges.

use super::super::PanelAxis;

/// Stable id of the root layout split.
pub const LAYOUT_ROOT_ID: &str = "main-layout";
/// Stable id of the default workspace split.
pub const LAYOUT_WORKSPACE_ID: &str = "workspace";

/// Metadata for a panel that can be added to the layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutPanelSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

/// Every panel that can be added from the layout editor.
pub const LAYOUT_PANEL_CATALOG: [LayoutPanelSpec; 6] = [
    LayoutPanelSpec {
        id: "channel-tree-sidebar",
        label: "Channel Tree",
        description: "Server channel and user tree with context menus.",
    },
    LayoutPanelSpec {
        id: "video-stage",
        label: "Video Stage",
        description: "Shared video streams in grid or focused view.",
    },
    LayoutPanelSpec {
        id: "chat-panel",
        label: "Chat",
        description: "Channel, server, and private conversations.",
    },
    LayoutPanelSpec {
        id: "audio-panel-card",
        label: "Audio & Voice",
        description: "Live microphone and speaker diagnostics.",
    },
    LayoutPanelSpec {
        id: "mumble-summary-card",
        label: "Mumble Summary",
        description: "Read-only Mumble session summary.",
    },
    LayoutPanelSpec {
        id: "vdo-summary-card",
        label: "Screen Share Diagnostics",
        description: "VDO.ninja signaling and stream diagnostics.",
    },
];

/// Returns the catalog entry for `panel_id`, if known.
pub fn panel_spec(panel_id: &str) -> Option<&'static LayoutPanelSpec> {
    LAYOUT_PANEL_CATALOG.iter().find(|spec| spec.id == panel_id)
}

/// Returns a human-readable label for any panel id.
pub fn panel_label(panel_id: &str) -> &str {
    panel_spec(panel_id).map_or(panel_id, |spec| spec.label)
}

/// Main axis of a layout split.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LayoutOrientation {
    /// Children are laid out left-to-right.
    #[default]
    Horizontal,
    /// Children are stacked top-to-bottom.
    Vertical,
}

impl LayoutOrientation {
    pub const ALL: [Self; 2] = [Self::Horizontal, Self::Vertical];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
        }
    }

    pub const fn axis(self) -> PanelAxis {
        match self {
            Self::Horizontal => PanelAxis::Width,
            Self::Vertical => PanelAxis::Height,
        }
    }

    pub const fn flipped(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }
}

/// How a split lays out its children.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SplitKind {
    /// Resizable linear split with drag handles between children.
    #[default]
    Split,
    /// Tabbed group that shows only the active child.
    Tabs,
}

impl SplitKind {
    pub const ALL: [Self; 2] = [Self::Split, Self::Tabs];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Split => "split",
            Self::Tabs => "tabs",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Split => "Split",
            Self::Tabs => "Tabs",
        }
    }
}

/// Docking edge a panel can be moved to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PanelDock {
    Left,
    Right,
    Top,
    Bottom,
}

impl PanelDock {
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Top => "Top",
            Self::Bottom => "Bottom",
        }
    }

    pub const fn orientation(self) -> LayoutOrientation {
        match self {
            Self::Left | Self::Right => LayoutOrientation::Horizontal,
            Self::Top | Self::Bottom => LayoutOrientation::Vertical,
        }
    }

    pub const fn inserts_at_start(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }
}
