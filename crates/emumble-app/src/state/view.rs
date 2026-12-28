//! Phase 6 Rune shell composition: top bar, channel tree, video stage, chat, status bar, modals.

use super::theme;
mod chat;
mod context_menu;
mod icons;
mod modals;
mod notifications;
mod panels;
mod sidebar;
mod stage;
mod status;
mod top_bar;
mod widgets;
mod workspace;

use rune::tok;
use rune::{El, col, icon, row, text};

use super::{AppState, PanelAxis, VideoFramePresenter};

/// Installs the Rune waker used for inline chat image decoding.
pub(crate) fn init_chat_images(waker: rune::Waker) {
    chat::init_images(waker);
}

pub fn view_with_frames(s: &AppState, frames: Option<&VideoFramePresenter>) -> El {
    let t = theme::current_theme();
    let mut root = col()
        .key("app-root")
        .w_full()
        .h_full()
        .gap(theme::current_space(tok::space::S2))
        .padding(theme::current_space(tok::space::S3))
        .fill(t.bg)
        .on_paste_content(|s: &mut AppState, content, _tx| {
            chat::handle_image_paste(s, content);
        })
        .child(top_bar::render(s));

    if s.has_active_local_share() {
        root = root.child(
            row()
                .key("sharing-banner")
                .w_full()
                .gap(theme::current_space(tok::space::S2))
                .items_center()
                .justify_between()
                .padding(theme::current_space(tok::space::S2))
                .radius(tok::radius::SM)
                .fill(t.card)
                .border(1.0, theme::current_accent(4))
                .child(
                    row()
                        .gap(theme::current_space(tok::space::S1))
                        .items_center()
                        .child(
                            icon(&icons::BROADCAST, 14.0)
                                .key("sharing-banner-icon")
                                .color(theme::current_accent(4)),
                        )
                        .child(
                            text("Sharing Screen")
                                .key("sharing-banner-label")
                                .font(rune::tok::type_::LABEL)
                                .color(theme::current_accent(4)),
                        ),
                )
                .child(row().gap(theme::current_space(tok::space::S1)).child(
                    widgets::icon_button(
                        "sharing-banner-stop",
                        "sharing-banner-stop-icon",
                        "Stop Sharing",
                        &icons::CLOSE,
                        theme::current_accent(2),
                        super::UiAction::StopSharing,
                    ),
                )),
        );
    }

    let mut layout = row()
        .key("main-layout")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(theme::current_space(tok::space::S3))
        .children(panels::resizable_panel(
            s,
            "channel-tree-sidebar",
            PanelAxis::Width,
            sidebar::render(s),
        ));
    layout = layout.child(workspace::render(s, frames));
    root = root.child(layout);

    root = root.child(status::render(s));
    for modal in modals::render(s) {
        root = root.child(modal);
    }
    if let Some(center) = notifications::render_center(s) {
        root = root.child(center);
    }
    if let Some(toasts) = notifications::render_toasts(s) {
        root = root.child(toasts);
    }
    if let Some(menu) = context_menu::render(s) {
        root = root.child(menu);
    }
    root
}
