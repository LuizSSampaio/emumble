//! Right workspace: collapsible video stage, chat, and audio diagnostics.

use super::super::theme;
use rune::tok;
use rune::{El, col};

use super::super::audio_views::render_audio_panel;
use super::super::mumble_views::render_mumble_summary;
use super::super::vdo_views::render_vdo_summary;
use super::super::{AppState, PanelAxis, VideoFramePresenter};
use super::chat as chat_view;
use super::panels::resizable_panel;
use super::stage as stage_view;

pub(super) fn render(s: &AppState, frames: Option<&VideoFramePresenter>) -> El {
    let mut workspace = col()
        .key("workspace")
        .w_full()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .gap(theme::current_space(tok::space::S2))
        .scroll(rune::ScrollSpec::default())
        .children(resizable_panel(
            s,
            "video-stage",
            PanelAxis::Height,
            stage_view::render(s, frames),
        ))
        .children(resizable_panel(
            s,
            "chat-panel",
            PanelAxis::Height,
            chat_view::render(s),
        ));

    if s.settings.ui.show_audio_voice_panel {
        workspace = workspace.children(resizable_panel(
            s,
            "audio-panel-card",
            PanelAxis::Height,
            render_audio_panel(s),
        ));
    }
    if s.settings.ui.show_mumble_session_summary
        && let Some(summary) = render_mumble_summary(s)
    {
        workspace = workspace.children(resizable_panel(
            s,
            "mumble-summary-card",
            PanelAxis::Height,
            summary,
        ));
    }
    if let Some(summary) = render_vdo_summary(s) {
        workspace = workspace.children(resizable_panel(
            s,
            "vdo-summary-card",
            PanelAxis::Height,
            summary,
        ));
    }
    workspace
}
