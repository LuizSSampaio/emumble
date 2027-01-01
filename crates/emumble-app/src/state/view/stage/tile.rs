//! Individual video tile with pixel surface, stream badges, stats overlay, and controls.

mod badges;
mod controls;

use super::super::super::theme;
use emumble_core::{VdoRoleDto, VdoStreamInfoDto, VdoStreamStateDto};
use rune::tok::{self, type_};
use rune::{El, SurfaceFit, col, el, row, text};

use super::super::super::models::StreamControl;
use super::super::super::{AppState, UiAction, VideoFramePresenter};
use super::super::icons;
use super::super::widgets::{icon_badge, icon_button};

pub(super) fn render_tile(
    s: &AppState,
    frames: Option<&VideoFramePresenter>,
    stream: &VdoStreamInfoDto,
    focused: bool,
) -> El {
    let t = theme::current_theme();
    let sid = stream.stream_id.clone();
    let is_local = stream.role == VdoRoleDto::Publish;
    let preview_paused = is_local && s.is_local_preview_effectively_paused();
    let auto_paused = is_local && s.is_local_preview_auto_paused();
    let show_advanced = s.settings.ui.show_advanced_screen_share;
    let control: StreamControl = s.stage.control(&sid);
    let metrics = s.vdo_metrics.get(&sid);
    let frame_meta = s.vdo_frames.get(&sid);
    let presented_dims = frames.and_then(|presenter| presenter.dimensions(&sid));
    let dims = badges::effective_dims(stream, metrics, frame_meta, presented_dims);
    let title = tile_title(stream, is_local, &sid);
    let state_label = tile_state_label(stream, is_local, preview_paused, show_advanced);
    let size = if focused {
        (640.0, 360.0)
    } else {
        (240.0, 135.0)
    };
    let mut tile = super::super::context_menu::attach(
        col()
            .key(format!("stream-tile-{sid}"))
            .grow(1.0)
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .padding(theme::current_space(tok::space::S2))
            .radius(tok::radius::SM)
            .clip_rounded(tok::radius::SM)
            .fill(t.control_track)
            .border(
                1.0,
                if focused {
                    theme::current_accent(4)
                } else {
                    t.card_border
                },
            ),
        super::super::super::ContextTarget::VideoTile(sid.clone()),
    )
    .child(
        row()
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .items_center()
            .justify_between()
            .child(
                text(title)
                    .key(format!("stream-sharer-{sid}"))
                    .grow(1.0)
                    .min_w(0.0)
                    .font(type_::LABEL)
                    .color(t.text)
                    .truncate(),
            )
            .child(icon_badge(
                &format!("stream-state-{sid}"),
                state_label,
                if preview_paused {
                    &icons::PAUSE
                } else {
                    &icons::BROADCAST
                },
                if preview_paused {
                    theme::current_accent(3)
                } else {
                    theme::current_accent(4)
                },
                t.card,
            )),
    );

    if preview_paused {
        tile = tile.child(render_paused_preview(
            &sid,
            size,
            auto_paused,
            s.stage.local_preview_paused,
        ));
    } else {
        match frames.and_then(|presenter| presenter.pixels(&sid)) {
            Some(pixels) => {
                tile = tile.child(
                    el().key(format!("video-frame-{sid}"))
                        .w_full()
                        .max_w(size.0)
                        .h(size.1)
                        .radius(tok::radius::SM)
                        .clip_rounded(tok::radius::SM)
                        .pixels_fit(pixels, SurfaceFit::Fit),
                );
            }
            None => {
                let placeholder = if is_local {
                    "Starting screen preview..."
                } else {
                    "Waiting for video frames..."
                };
                tile = tile.child(
                    col()
                        .key(format!("video-frame-placeholder-{sid}"))
                        .w_full()
                        .max_w(size.0)
                        .h(size.1)
                        .min_w(0.0)
                        .items_center()
                        .justify_center()
                        .radius(tok::radius::SM)
                        .clip_rounded(tok::radius::SM)
                        .fill(t.card)
                        .child(
                            text(placeholder)
                                .font(type_::LABEL)
                                .color(t.text_secondary)
                                .wrap_anywhere(),
                        ),
                );
            }
        }
    }

    tile = tile.child(badges::render_badges(stream, metrics, dims, &sid));

    if show_advanced && control.stats_overlay {
        tile = tile.child(
            text(badges::stats_overlay_text(stream, metrics, dims, control))
                .key(format!("stream-stats-{sid}"))
                .font(type_::MONO_CAPTION.mono())
                .color(t.text_secondary)
                .wrap_anywhere(),
        );
    }

    tile.child(controls::render_controls(
        s,
        stream,
        &sid,
        control,
        is_local,
        show_advanced,
    ))
}

fn tile_title(stream: &VdoStreamInfoDto, is_local: bool, sid: &str) -> String {
    if is_local {
        if stream.label.is_empty() || stream.label == sid {
            "Your Screen Share".to_owned()
        } else {
            format!("Your Preview · {}", stream.label)
        }
    } else {
        stream
            .publisher_name
            .clone()
            .or_else(|| (!stream.label.is_empty()).then(|| stream.label.clone()))
            .unwrap_or_else(|| format!("Stream {sid}"))
    }
}

fn tile_state_label(
    stream: &VdoStreamInfoDto,
    is_local: bool,
    preview_paused: bool,
    show_advanced: bool,
) -> String {
    if show_advanced {
        return format!("{:?}", stream.state);
    }
    if is_local {
        return if preview_paused {
            "Preview Paused".to_owned()
        } else {
            "Live".to_owned()
        };
    }
    match stream.state {
        VdoStreamStateDto::Active => "Live".to_owned(),
        VdoStreamStateDto::Announced | VdoStreamStateDto::Negotiating => "Connecting".to_owned(),
        VdoStreamStateDto::Failed => "Failed".to_owned(),
        VdoStreamStateDto::Stopped => "Ended".to_owned(),
    }
}

fn render_paused_preview(
    sid: &str,
    size: (f32, f32),
    auto_paused: bool,
    manually_paused: bool,
) -> El {
    let t = theme::current_theme();
    let label = if auto_paused {
        "Preview auto-paused in background"
    } else {
        "Preview paused"
    };
    let mut box_el = col()
        .key(format!("video-frame-paused-{sid}"))
        .w_full()
        .max_w(size.0)
        .h(size.1)
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S2))
        .items_center()
        .justify_center()
        .radius(tok::radius::SM)
        .clip_rounded(tok::radius::SM)
        .fill(t.card)
        .child(
            text(label)
                .key(format!("video-frame-paused-label-{sid}"))
                .font(type_::LABEL)
                .color(t.text),
        )
        .child(
            text("Your screen is still being shared to viewers.")
                .font(type_::LABEL)
                .color(t.text_secondary)
                .wrap_anywhere(),
        );
    if manually_paused {
        box_el = box_el.child(icon_button(
            &format!("video-frame-resume-{sid}"),
            &format!("video-frame-resume-{sid}-icon"),
            "Resume Preview",
            &icons::PLAY,
            theme::current_accent(4),
            UiAction::SetLocalPreviewPaused(false),
        ));
    }
    box_el
}
