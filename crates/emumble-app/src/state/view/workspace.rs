//! Panel body resolution for the customizable workspace layout.

use rune::tok::{self, type_};
use rune::{El, col, text};

use super::super::audio_views::render_audio_panel;
use super::super::mumble_views::render_mumble_summary;
use super::super::theme;
use super::super::vdo_views::render_vdo_summary;
use super::super::{AppState, VideoFramePresenter, panel_label};
use super::chat as chat_view;
use super::sidebar as sidebar_view;
use super::stage as stage_view;

/// Renders the body for any panel id, or `None` when the panel has no data to show.
pub(super) fn render_panel(
    s: &AppState,
    panel_id: &str,
    frames: Option<&VideoFramePresenter>,
) -> Option<El> {
    match panel_id {
        "channel-tree-sidebar" => Some(sidebar_view::render(s)),
        "video-stage" => Some(stage_view::render(s, frames)),
        "chat-panel" => Some(chat_view::render(s)),
        "audio-panel-card" => Some(render_audio_panel(s)),
        "mumble-summary-card" => render_mumble_summary(s),
        "vdo-summary-card" => render_vdo_summary(s),
        other => Some(placeholder_panel(s, other)),
    }
}

fn placeholder_panel(_s: &AppState, panel_id: &str) -> El {
    let t = theme::current_theme();
    col()
        .key(panel_id.to_owned())
        .w_full()
        .h_full()
        .min_w(0.0)
        .padding(theme::current_space(tok::space::S3))
        .gap(theme::current_space(tok::space::S1))
        .radius(tok::radius::MD)
        .clip_rounded(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            text(panel_label(panel_id).to_owned())
                .font(type_::SECTION)
                .color(t.text_secondary),
        )
        .child(
            text("Empty panel slot")
                .key("layout-panel-placeholder-label")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
}
