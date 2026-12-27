//! Phase 6 Rune shell composition: top bar, channel tree, video stage, chat, status bar, modals.

mod chat;
mod context_menu;
mod modals;
mod panels;
mod sidebar;
mod stage;
mod status;
mod top_bar;
mod widgets;
mod workspace;

use rune::tok;
use rune::{El, col, row, text};

use super::{AppState, PanelAxis, VideoFramePresenter};

pub fn view_with_frames(s: &AppState, frames: Option<&VideoFramePresenter>) -> El {
    let t = tok::theme(true);
    let mut root = col()
        .key("app-root")
        .w_full()
        .h_full()
        .gap(tok::space::S2)
        .padding(tok::space::S3)
        .fill(t.bg)
        .child(top_bar::render(s));

    if s.has_active_local_share() {
        root = root.child(
            row()
                .key("sharing-banner")
                .w_full()
                .gap(tok::space::S2)
                .items_center()
                .justify_between()
                .padding(tok::space::S2)
                .radius(tok::radius::SM)
                .fill(t.card)
                .border(1.0, tok::accent(4, true))
                .child(
                    text("Sharing Screen")
                        .key("sharing-banner-label")
                        .font(rune::tok::type_::LABEL)
                        .color(tok::accent(4, true)),
                )
                .child(row().gap(tok::space::S1).child(widgets::button(
                    "sharing-banner-stop",
                    "Stop Sharing",
                    super::UiAction::StopSharing,
                ))),
        );
    }

    let mut layout = row()
        .key("main-layout")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(tok::space::S3)
        .children(panels::resizable_panel(
            s,
            "channel-tree-sidebar",
            PanelAxis::Width,
            sidebar::render(s),
        ));
    layout = layout.child(workspace::render(s, frames));
    root = root.child(layout);

    root = root.child(status::render(s));
    root = root.child(modals::render(s));
    root
}
