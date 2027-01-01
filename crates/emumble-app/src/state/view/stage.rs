//! Multi-stream video stage with grid/focus layouts and latest-frame pixel rendering.

use super::super::theme;
mod tile;

use std::collections::BTreeSet;

use emumble_core::{VdoRoleDto, VdoStreamInfoDto, VdoStreamStateDto};
use rune::tok::{self, type_};
use rune::{El, ScrollSpec, col, row, text};

use super::super::models::grid_dimensions;
use super::super::{AppState, StageLayout, UiAction, VideoFramePresenter};
use super::icons;
use super::widgets::{icon_button, icon_button_enabled, line};

pub(super) fn render(s: &AppState, frames: Option<&VideoFramePresenter>) -> El {
    let t = theme::current_theme();
    let streams = stage_streams(s);
    let header = row()
        .w_full()
        .min_w(0.0)
        .items_center()
        .justify_between()
        .flex_wrap()
        .child(
            text("Video Stage")
                .key("video-stage-title")
                .font(type_::SECTION)
                .color(t.text_secondary)
                .shrink_by(0.0),
        )
        .child(
            row()
                .min_w(0.0)
                .gap(theme::current_space(tok::space::S1))
                .items_center()
                .flex_wrap()
                .child(icon_button_enabled(
                    "stage-layout-grid",
                    "stage-layout-grid-icon",
                    "Grid View",
                    &icons::GRID,
                    theme::current_accent(4),
                    UiAction::SetStageLayout(StageLayout::Grid),
                    s.stage.layout != StageLayout::Grid,
                ))
                .child(icon_button_enabled(
                    "stage-layout-focus",
                    "stage-layout-focus-icon",
                    "Focus View",
                    &icons::FOCUS,
                    theme::current_accent(0),
                    UiAction::SetStageLayout(StageLayout::Focus),
                    s.stage.layout != StageLayout::Focus,
                ))
                .child(if s.stage.layout == StageLayout::Fullscreen {
                    icon_button(
                        "stage-fullscreen-toggle",
                        "stage-fullscreen-toggle-icon",
                        "Exit Fullscreen",
                        &icons::COLLAPSE,
                        theme::current_accent(2),
                        UiAction::ToggleStageFullscreen,
                    )
                } else {
                    icon_button(
                        "stage-fullscreen-toggle",
                        "stage-fullscreen-toggle-icon",
                        "Fullscreen",
                        &icons::FULLSCREEN,
                        theme::current_accent(0),
                        UiAction::ToggleStageFullscreen,
                    )
                }),
        );

    let body = if streams.is_empty() {
        col()
            .key("video-stage-empty")
            .w_full()
            .padding(theme::current_space(tok::space::S6))
            .items_center()
            .child(
                text("No active streams. Watch a shared stream from chat or share your screen.")
                    .font(type_::LABEL)
                    .color(t.text_secondary)
                    .wrap_anywhere(),
            )
    } else if s.stage.layout == StageLayout::Focus {
        render_focus(s, frames, &streams)
    } else {
        render_grid(s, frames, &streams)
    };

    let mut stage = super::context_menu::attach(
        col()
            .key("video-stage")
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S2))
            .padding(theme::current_space(tok::space::S3))
            .radius(tok::radius::MD)
            .clip_rounded(tok::radius::MD)
            .fill(t.card)
            .border(1.0, t.card_border),
        super::super::ContextTarget::VideoStage,
    )
    .child(header);
    if s.settings.ui.show_advanced_screen_share {
        stage = stage.child(
            text(format!("Layout: {}", s.stage.layout.label()))
                .key("stage-layout-label")
                .font(type_::MONO_CAPTION.mono())
                .color(t.text_secondary),
        );
    }
    stage.child(
        col()
            .key("video-stage-body")
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(body),
    )
}

fn stage_streams(s: &AppState) -> Vec<VdoStreamInfoDto> {
    let mut local_ids = BTreeSet::new();
    for (id, info) in &s.vdo_streams {
        if info.role == VdoRoleDto::Publish
            && !matches!(
                info.state,
                VdoStreamStateDto::Stopped | VdoStreamStateDto::Failed
            )
        {
            local_ids.insert(id.clone());
        }
    }
    let mut remote_ids = BTreeSet::new();
    for (id, info) in &s.vdo_streams {
        if info.role == VdoRoleDto::Subscribe
            && info.state != VdoStreamStateDto::Stopped
            && !local_ids.contains(id)
        {
            remote_ids.insert(id.clone());
        }
    }
    for id in &s.chat.watched_streams {
        if !local_ids.contains(id) {
            remote_ids.insert(id.clone());
        }
    }
    local_ids
        .into_iter()
        .map(|id| resolve_stream_info(s, id, VdoRoleDto::Publish))
        .chain(
            remote_ids
                .into_iter()
                .map(|id| resolve_stream_info(s, id, VdoRoleDto::Subscribe)),
        )
        .collect()
}

fn resolve_stream_info(s: &AppState, id: String, fallback_role: VdoRoleDto) -> VdoStreamInfoDto {
    let discovered = s
        .vdo_channel_streams
        .values()
        .flatten()
        .find(|stream| stream.stream_id == id);
    match s.vdo_streams.get(&id).cloned() {
        Some(mut info) => {
            if let Some(disc) = discovered {
                if info.publisher_name.is_none() {
                    info.publisher_name = disc.publisher_name.clone();
                }
                if info.label.is_empty() || info.label == info.stream_id {
                    info.label = disc.label.clone();
                }
                info.has_audio |= disc.has_audio;
                info.password_protected |= disc.password_protected;
            }
            info
        }
        None => VdoStreamInfoDto {
            stream_id: id.clone(),
            room_id: String::new(),
            label: discovered.map_or_else(|| id.clone(), |d| d.label.clone()),
            peer_id: None,
            publisher_name: discovered.and_then(|d| d.publisher_name.clone()),
            role: fallback_role,
            state: VdoStreamStateDto::Negotiating,
            channel_id: discovered
                .map(|d| d.channel_id)
                .or_else(|| s.current_channel_id()),
            has_audio: discovered.is_none_or(|d| d.has_audio),
            password_protected: discovered.is_some_and(|d| d.password_protected),
            video_codec: None,
            width: None,
            height: None,
            generation: None,
        },
    }
}

fn render_grid(
    s: &AppState,
    frames: Option<&VideoFramePresenter>,
    streams: &[VdoStreamInfoDto],
) -> El {
    let (cols, _rows) = grid_dimensions(streams.len());
    let mut grid_col = col()
        .key("stage-grid")
        .w_full()
        .gap(theme::current_space(tok::space::S2));
    for chunk in streams.chunks(cols.max(1)) {
        let mut grid_row = row()
            .w_full()
            .gap(theme::current_space(tok::space::S2))
            .items_start();
        for stream in chunk {
            grid_row = grid_row.child(tile::render_tile(s, frames, stream, false));
        }
        grid_col = grid_col.child(grid_row);
    }
    grid_col
}

fn render_focus(
    s: &AppState,
    frames: Option<&VideoFramePresenter>,
    streams: &[VdoStreamInfoDto],
) -> El {
    let focused_id = s
        .stage
        .focused_stream
        .clone()
        .filter(|id| streams.iter().any(|st| &st.stream_id == id))
        .unwrap_or_else(|| streams[0].stream_id.clone());
    let mut strip = row()
        .key("stage-focus-strip")
        .w_full()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S1))
        .flex_wrap();
    for stream in streams {
        strip = strip.child(icon_button_enabled(
            &format!("stage-focus-chip-{}", stream.stream_id),
            &format!("stage-focus-chip-{}-icon", stream.stream_id),
            stream.label.clone(),
            &icons::FOCUS,
            theme::current_accent(0),
            UiAction::FocusStream(stream.stream_id.clone()),
            stream.stream_id != focused_id,
        ));
    }
    let main = streams
        .iter()
        .find(|st| st.stream_id == focused_id)
        .map(|st| tile::render_tile(s, frames, st, true))
        .unwrap_or_else(|| line("stage-focus-missing", "Stream ended", true));
    col()
        .key("stage-focus")
        .w_full()
        .gap(theme::current_space(tok::space::S2))
        .child(main)
        .child(strip)
}
