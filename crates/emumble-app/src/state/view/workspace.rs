//! Right workspace: collapsible video stage, chat, and resizable diagnostics panels.

use rune::El;

use super::super::audio_views::render_audio_panel;
use super::super::mumble_views::render_mumble_summary;
use super::super::vdo_views::render_vdo_summary;
use super::super::{AppState, PanelAxis, VideoFramePresenter};
use super::chat as chat_view;
use super::panels::resizable_panel_group;
use super::stage as stage_view;

pub(super) fn render(s: &AppState, frames: Option<&VideoFramePresenter>) -> El {
    let mut panels: Vec<(&str, El)> = vec![
        ("video-stage", stage_view::render(s, frames)),
        ("chat-panel", chat_view::render(s)),
    ];
    if s.settings.ui.show_audio_voice_panel {
        panels.push(("audio-panel-card", render_audio_panel(s)));
    }
    if s.settings.ui.show_mumble_session_summary
        && let Some(summary) = render_mumble_summary(s)
    {
        panels.push(("mumble-summary-card", summary));
    }
    if s.settings.ui.show_vdo_debug_panel
        && let Some(summary) = render_vdo_summary(s)
    {
        panels.push(("vdo-summary-card", summary));
    }
    resizable_panel_group(s, "workspace", PanelAxis::Height, panels)
}
