//! Right workspace: collapsible video stage, chat, audio/notifications diagnostics.

use super::super::theme;
use emumble_core::NoticeLevel;
use rune::tok::{self, type_};
use rune::{El, col, icon, row, text};

use super::super::audio_views::render_audio_panel;
use super::super::mumble_views::render_mumble_summary;
use super::super::vdo_views::render_vdo_summary;
use super::super::{AppState, PanelAxis, VideoFramePresenter};
use super::chat as chat_view;
use super::icons;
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
        ))
        .children(resizable_panel(
            s,
            "notifications-card",
            PanelAxis::Height,
            render_notifications(s),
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

fn render_notifications(s: &AppState) -> El {
    let t = theme::current_theme();
    let mut list = col()
        .key("notifications-list")
        .w_full()
        .gap(theme::current_space(tok::space::S1));
    if s.notifications.is_empty() {
        list = list.child(
            text("No notifications")
                .key("notifications-empty")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    } else {
        let start = s.notifications.len().saturating_sub(10);
        for (idx, (level, message)) in s.notifications.iter().enumerate().skip(start).rev() {
            let (level_glyph, level_color) = match level {
                NoticeLevel::Info => (&icons::INFO, t.text_secondary),
                NoticeLevel::Warning => (&icons::WARNING, theme::current_accent(3)),
                NoticeLevel::Error => (&icons::ERROR, theme::current_accent(2)),
            };
            let prefix = match level {
                NoticeLevel::Info => "INFO",
                NoticeLevel::Warning => "WARN",
                NoticeLevel::Error => "ERROR",
            };
            list = list.child(
                row()
                    .key(format!("notice-{idx}"))
                    .w_full()
                    .gap(theme::current_space(tok::space::S2))
                    .items_start()
                    .child(
                        icon(level_glyph, 12.0)
                            .key(format!("notice-{idx}-icon"))
                            .color(level_color),
                    )
                    .child(
                        text(prefix)
                            .font(type_::MONO_CAPTION.mono())
                            .color(level_color),
                    )
                    .child(
                        text(message.clone())
                            .grow(1.0)
                            .min_w(0.0)
                            .font(type_::LABEL)
                            .color(t.text)
                            .wrap(),
                    ),
            );
        }
    }
    col()
        .key("notifications-card")
        .w_full()
        .padding(theme::current_space(tok::space::S3))
        .gap(theme::current_space(tok::space::S1))
        .radius(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            row()
                .gap(theme::current_space(tok::space::S1))
                .items_center()
                .child(
                    icon(&icons::BELL, 14.0)
                        .key("notifications-icon")
                        .color(theme::current_accent(3)),
                )
                .child(
                    text("Notifications")
                        .font(type_::SECTION)
                        .color(t.text_secondary),
                ),
        )
        .child(list)
}
