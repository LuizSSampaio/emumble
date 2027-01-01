//! Layout customization: split orientation, split kind, moving, docking, adding, and removing panels.

use rune::tok;
use rune::{El, col, row};

use super::super::super::super::{
    AppState, LAYOUT_PANEL_CATALOG, LAYOUT_ROOT_ID, LAYOUT_WORKSPACE_ID, LayoutAction, LayoutNode,
    LayoutOrientation, LayoutSplit, PanelDock, SplitKind, UiAction, default_layout_root,
    panel_label,
};
use super::controls::{
    Filter, choice_button, secondary_button_enabled, section, setting_row, space,
};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let mut out = Vec::new();
    if let Some(structure) = section(
        "settings-layout-structure-section",
        "Layout Structure",
        structure_rows(s, filter),
    ) {
        out.push(structure);
    }
    if let Some(panels) = section(
        "settings-layout-panels-section",
        "Visible Panels",
        panel_rows(s, filter),
    ) {
        out.push(panels);
    }
    if let Some(add) = section(
        "settings-layout-add-section",
        "Add Panels",
        add_rows(s, filter),
    ) {
        out.push(add);
    }
    out
}

fn split_ids(split: &LayoutSplit, out: &mut Vec<String>) {
    out.push(split.id.clone());
    for child in &split.children {
        if let Some(nested) = child.as_split() {
            split_ids(nested, out);
        }
    }
}

fn split_label(split_id: &str) -> &str {
    match split_id {
        LAYOUT_ROOT_ID => "Main Layout",
        LAYOUT_WORKSPACE_ID => "Workspace",
        other => other,
    }
}

fn structure_rows(s: &AppState, filter: &Filter) -> Vec<Option<El>> {
    let mut ids = Vec::new();
    split_ids(s.layout.root(), &mut ids);
    let mut rows = Vec::new();
    for split_id in ids {
        let Some(split) = s.layout.split(&split_id) else {
            continue;
        };
        let mut orientation_row = row()
            .key(format!("settings-layout-orientation-{split_id}"))
            .gap(space(tok::space::S1));
        for orientation in LayoutOrientation::ALL {
            orientation_row = orientation_row.child(choice_button(
                &format!(
                    "settings-layout-orientation-{split_id}-{}",
                    orientation.key()
                ),
                orientation.label(),
                split.orientation == orientation,
                UiAction::Layout(LayoutAction::SetSplitOrientation {
                    split_id: split_id.clone(),
                    orientation,
                }),
            ));
        }
        let mut kind_row = row()
            .key(format!("settings-layout-kind-{split_id}"))
            .gap(space(tok::space::S1));
        for kind in SplitKind::ALL {
            kind_row = kind_row.child(choice_button(
                &format!("settings-layout-kind-{split_id}-{}", kind.key()),
                kind.label(),
                split.kind == kind,
                UiAction::Layout(LayoutAction::SetSplitKind {
                    split_id: split_id.clone(),
                    kind,
                }),
            ));
        }
        let control = col()
            .gap(space(tok::space::S1))
            .items_end()
            .child(orientation_row)
            .child(kind_row);
        let label = format!("Split: {}", split_label(&split_id));
        rows.push(setting_row(
            &format!("settings-layout-split-{split_id}"),
            filter,
            &label,
            "Change this group's orientation or split type.",
            &[
                "layout",
                "panel",
                "orientation",
                "horizontal",
                "vertical",
                "split",
                "tabs",
                split_label(&split_id),
                split_id.as_str(),
            ],
            control,
        ));
    }
    rows.push(setting_row(
        "settings-layout-reset-row",
        filter,
        "Reset layout",
        "Restore the default panel arrangement and bring back hidden panels.",
        &["reset", "default", "layout", "panel", "restore"],
        secondary_button_enabled(
            "settings-layout-reset",
            "Reset Layout",
            UiAction::Layout(LayoutAction::ResetLayout),
            s.layout.root() != &default_layout_root() || !s.layout.removed().is_empty(),
        ),
    ));
    rows
}

fn panel_rows(s: &AppState, filter: &Filter) -> Vec<Option<El>> {
    let root = s.resolved_layout_root();
    let mut rows = Vec::new();
    for panel_id in root.panel_ids() {
        let Some((parent, index, count)) = root.panel_location(&panel_id) else {
            continue;
        };
        let parent = parent.to_owned();
        let label = panel_label(&panel_id).to_owned();
        let mut move_row = row()
            .key(format!("settings-layout-move-row-{panel_id}"))
            .gap(space(tok::space::S1));
        move_row = move_row.child(secondary_button_enabled(
            &format!("settings-layout-move-earlier-{panel_id}"),
            "Earlier",
            UiAction::Layout(LayoutAction::MovePanel {
                panel_id: panel_id.clone(),
                target_split: Some(parent.clone()),
                index: index.saturating_sub(1),
            }),
            index > 0,
        ));
        move_row = move_row.child(secondary_button_enabled(
            &format!("settings-layout-move-later-{panel_id}"),
            "Later",
            UiAction::Layout(LayoutAction::MovePanel {
                panel_id: panel_id.clone(),
                target_split: Some(parent.clone()),
                index: (index + 1).min(count),
            }),
            index + 1 < count,
        ));
        let next_panel = root
            .find_split(&parent)
            .and_then(|split| split.children.get(index + 1))
            .and_then(|node| match node {
                LayoutNode::Panel(id) => Some(id.clone()),
                LayoutNode::Split(_) => None,
            });
        if let Some(second) = next_panel {
            move_row = move_row.child(secondary_button_enabled(
                &format!("settings-layout-swap-{panel_id}"),
                "Swap Next",
                UiAction::Layout(LayoutAction::SwapPanels {
                    first: panel_id.clone(),
                    second,
                }),
                true,
            ));
        }
        let mut dock_row = row()
            .key(format!("settings-layout-dock-row-{panel_id}"))
            .gap(space(tok::space::S1));
        for dock in PanelDock::ALL {
            dock_row = dock_row.child(secondary_button_enabled(
                &format!("settings-layout-dock-{panel_id}-{}", dock.key()),
                dock.label(),
                UiAction::Layout(LayoutAction::DockPanel {
                    panel_id: panel_id.clone(),
                    dock,
                }),
                !already_docked(s, &parent, index, count, dock),
            ));
        }
        let mut control = col()
            .gap(space(tok::space::S1))
            .items_end()
            .child(move_row)
            .child(dock_row);
        if parent != LAYOUT_WORKSPACE_ID {
            let workspace_index = root
                .find_split(LAYOUT_WORKSPACE_ID)
                .map_or(0, |split| split.children.len());
            control = control.child(secondary_button_enabled(
                &format!("settings-layout-to-workspace-{panel_id}"),
                "To Workspace",
                UiAction::Layout(LayoutAction::MovePanel {
                    panel_id: panel_id.clone(),
                    target_split: Some(LAYOUT_WORKSPACE_ID.to_owned()),
                    index: workspace_index,
                }),
                true,
            ));
        }
        control = control.child(secondary_button_enabled(
            &format!("settings-layout-remove-{panel_id}"),
            "Remove",
            UiAction::Layout(LayoutAction::RemovePanel {
                panel_id: panel_id.clone(),
            }),
            true,
        ));
        rows.push(setting_row(
            &format!("settings-layout-panel-{panel_id}"),
            filter,
            &label,
            &format!(
                "In {}. Move within the split, dock to an edge, or remove.",
                split_label(&parent)
            ),
            &[
                "layout", "panel", "move", "dock", "position", "remove", "hide", &label, &panel_id,
            ],
            control,
        ));
    }
    rows
}

fn add_rows(s: &AppState, filter: &Filter) -> Vec<Option<El>> {
    let visible = s.resolved_layout_root().panel_ids();
    let mut rows = Vec::new();
    for spec in LAYOUT_PANEL_CATALOG {
        if visible.iter().any(|id| id == spec.id) {
            continue;
        }
        let label = format!("Add {}", spec.label);
        rows.push(setting_row(
            &format!("settings-layout-add-row-{}", spec.id),
            filter,
            &label,
            spec.description,
            &["layout", "add", "new", "panel", "show", spec.label, spec.id],
            secondary_button_enabled(
                &format!("settings-layout-add-{}", spec.id),
                "Add Panel",
                UiAction::Layout(LayoutAction::AddPanel {
                    panel_id: spec.id.to_owned(),
                    target_split: None,
                    index: None,
                }),
                true,
            ),
        ));
    }
    rows
}

fn already_docked(s: &AppState, parent: &str, index: usize, count: usize, dock: PanelDock) -> bool {
    if parent != LAYOUT_ROOT_ID {
        return false;
    }
    let root = s.layout.root();
    if root.orientation != dock.orientation() {
        return false;
    }
    let edge = if dock.inserts_at_start() {
        0
    } else {
        count.saturating_sub(1)
    };
    index == edge
}
