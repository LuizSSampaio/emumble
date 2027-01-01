//! Renders the customizable panel layout tree, including tabs and nested splits.

use rune::tok::{self, type_};
use rune::{Color, El, col, el, row, text};

use super::super::theme;
use super::super::{
    AppState, LayoutAction, LayoutNode, LayoutSplit, SplitKind, UiAction, VideoFramePresenter,
    panel_label,
};
use super::panels::{resizable_panel, resizable_panel_group};
use super::workspace;

pub(super) fn render(s: &AppState, frames: Option<&VideoFramePresenter>) -> El {
    let root = s.resolved_layout_root();
    render_root(s, &root, frames)
}

fn render_root(s: &AppState, root: &LayoutSplit, frames: Option<&VideoFramePresenter>) -> El {
    if root.kind == SplitKind::Tabs {
        return render_tabs_split(s, root, frames);
    }
    let mut container = match root.orientation {
        super::super::LayoutOrientation::Horizontal => row(),
        super::super::LayoutOrientation::Vertical => col(),
    }
    .key(root.id.clone())
    .w_full()
    .grow(1.0)
    .min_w(0.0)
    .min_h(0.0)
    .gap(theme::current_space(tok::space::S3));

    let mut rendered: Vec<(&str, El)> = Vec::new();
    for child in &root.children {
        if let Some(body) = render_node(s, child, frames) {
            rendered.push((child.id(), body));
        }
    }
    let count = rendered.len();
    for (index, (child_id, body)) in rendered.into_iter().enumerate() {
        if index + 1 < count {
            let [panel, handle] = resizable_panel(s, child_id, root.orientation.axis(), body);
            container = container.child(panel).child(handle);
        } else {
            let body = body.w_full().h_full().min_w(0.0).min_h(0.0);
            let last = match root.orientation {
                super::super::LayoutOrientation::Horizontal => {
                    el().grow(1.0).min_w(0.0).h_full().clip_x().child(body)
                }
                super::super::LayoutOrientation::Vertical => {
                    el().grow(1.0).min_h(0.0).w_full().clip_y().child(body)
                }
            };
            container = container.child(last);
        }
    }
    container
}

fn render_node(
    s: &AppState,
    node: &LayoutNode,
    frames: Option<&VideoFramePresenter>,
) -> Option<El> {
    match node {
        LayoutNode::Panel(panel_id) => workspace::render_panel(s, panel_id, frames),
        LayoutNode::Split(split) if split.kind == SplitKind::Tabs => {
            Some(render_tabs_split(s, split, frames))
        }
        LayoutNode::Split(split) => Some(render_linear_split(s, split, frames)),
    }
}

fn render_linear_split(
    s: &AppState,
    split: &LayoutSplit,
    frames: Option<&VideoFramePresenter>,
) -> El {
    let mut panels: Vec<(&str, El)> = Vec::new();
    for child in &split.children {
        if let Some(body) = render_node(s, child, frames) {
            panels.push((child.id(), body));
        }
    }
    resizable_panel_group(s, &split.id, split.orientation.axis(), panels)
}

fn render_tabs_split(
    s: &AppState,
    split: &LayoutSplit,
    frames: Option<&VideoFramePresenter>,
) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let container = col()
        .key(split.id.clone())
        .w_full()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0);
    let mut bar = row()
        .key(format!("{}-tab-bar", split.id))
        .w_full()
        .gap(theme::current_space(tok::space::S1))
        .items_center();
    let active_index = if split.children.is_empty() {
        None
    } else {
        Some(split.active_tab.min(split.children.len() - 1))
    };
    for (index, child) in split.children.iter().enumerate() {
        let active = active_index == Some(index);
        let split_id = split.id.clone();
        let label = panel_label(child.id()).to_owned();
        bar = bar.child(super::context_menu::attach(
            el().key(format!("{}-tab-{}", split.id, child.id()))
                .role("tab")
                .label(label.clone())
                .checked(active)
                .px(theme::current_space(tok::space::S2))
                .py(theme::current_space(tok::space::S1))
                .radius(tok::radius::SM)
                .fill(if active { accent } else { t.control_track })
                .border(1.0, if active { accent } else { t.card_border })
                .hover(if active { accent } else { t.hover })
                .press(t.press)
                .on_press(move |s: &mut AppState| {
                    s.dispatch(UiAction::Layout(LayoutAction::SelectSplitTab {
                        split_id: split_id.clone(),
                        index,
                    }));
                })
                .child(text(label).font(type_::LABEL).color(if active {
                    Color::WHITE
                } else {
                    t.text
                })),
            super::super::ContextTarget::LayoutTab {
                split_id: split.id.clone(),
                index,
                panel_id: child.id().to_owned(),
            },
        ));
    }
    let content = active_index
        .and_then(|index| render_node(s, &split.children[index], frames))
        .unwrap_or_else(|| {
            col()
                .key(format!("{}-tab-empty", split.id))
                .fill(t.card)
                .padding(theme::current_space(tok::space::S3))
        });
    container.child(bar).child(
        el().key(format!("{}-tab-content", split.id))
            .w_full()
            .h_full()
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0)
            .child(content),
    )
}
