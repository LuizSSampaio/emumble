//! Individual video tile with pixel surface, stream badges, stats overlay, and controls.

use super::super::super::theme;
use emumble_core::{VdoMetricsDto, VdoStreamInfoDto};
use rune::tok::{self, type_};
use rune::{El, SurfaceFit, col, el, row, text};

use super::super::super::models::StreamControl;
use super::super::super::{AppState, UiAction, VideoFramePresenter};
use super::super::icons;
use super::super::widgets::{badge, icon_action, icon_badge, icon_button, line};

pub(super) fn render_tile(
    s: &AppState,
    frames: Option<&VideoFramePresenter>,
    stream: &VdoStreamInfoDto,
    focused: bool,
) -> El {
    let t = theme::current_theme();
    let sid = stream.stream_id.clone();
    let control: StreamControl = s.stage.control(&sid);
    let metrics = s.vdo_metrics.get(&sid);
    let sharer = stream
        .publisher_name
        .clone()
        .unwrap_or_else(|| format!("Stream {}", sid));
    let size = if focused {
        (640.0, 360.0)
    } else {
        (320.0, 180.0)
    };
    let mut tile = col()
        .key(format!("stream-tile-{sid}"))
        .grow(1.0)
        .min_w(240.0)
        .gap(theme::current_space(tok::space::S1))
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(t.control_track)
        .border(
            1.0,
            if focused {
                theme::current_accent(4)
            } else {
                t.card_border
            },
        )
        .child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text(sharer.clone())
                        .key(format!("stream-sharer-{sid}"))
                        .font(type_::LABEL)
                        .color(t.text),
                )
                .child(icon_badge(
                    &format!("stream-state-{sid}"),
                    format!("{:?}", stream.state),
                    &icons::BROADCAST,
                    theme::current_accent(4),
                    t.card,
                )),
        );

    match frames.and_then(|presenter| presenter.pixels(&sid)) {
        Some(pixels) => {
            tile = tile.child(
                el().key(format!("video-frame-{sid}"))
                    .size(size.0, size.1)
                    .radius(tok::radius::SM)
                    .pixels_fit(pixels, SurfaceFit::Fit),
            );
        }
        None => {
            tile = tile.child(
                col()
                    .key(format!("video-frame-placeholder-{sid}"))
                    .size(size.0, size.1)
                    .items_center()
                    .radius(tok::radius::SM)
                    .fill(t.card)
                    .child(
                        text("Waiting for video frames...")
                            .font(type_::LABEL)
                            .color(t.text_secondary),
                    ),
            );
        }
    }

    tile = tile.child(render_badges(stream, metrics, &sid));

    if control.stats_overlay {
        tile = tile.child(
            text(stats_overlay_text(stream, metrics, control))
                .key(format!("stream-stats-{sid}"))
                .font(type_::MONO_CAPTION.mono())
                .color(t.text_secondary)
                .wrap(),
        );
    }

    let mut controls = row()
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .w_full();
    controls = controls.child(icon_button(
        &format!("stream-mute-{sid}"),
        &format!("stream-mute-{sid}-icon"),
        if control.muted { "Unmute" } else { "Mute" },
        if control.muted {
            &icons::MIC_OFF
        } else {
            &icons::MIC
        },
        if control.muted {
            theme::current_accent(2)
        } else {
            theme::current_accent(4)
        },
        UiAction::SetStreamMuted {
            stream_id: sid.clone(),
            muted: !control.muted,
        },
    ));
    controls = controls.child(icon_action(
        &format!("stream-volume-down-{sid}"),
        &format!("stream-volume-down-{sid}-icon"),
        &icons::MINUS,
        t.text_secondary,
        UiAction::SetStreamGain {
            stream_id: sid.clone(),
            gain_millis: control.gain_millis.saturating_sub(100),
        },
    ));
    controls = controls.child(line(
        &format!("stream-volume-{sid}"),
        format!("{}%", u32::from(control.gain_millis) / 10),
        true,
    ));
    controls = controls.child(icon_action(
        &format!("stream-volume-up-{sid}"),
        &format!("stream-volume-up-{sid}-icon"),
        &icons::PLUS,
        t.text_secondary,
        UiAction::SetStreamGain {
            stream_id: sid.clone(),
            gain_millis: control.gain_millis.saturating_add(100).min(2000),
        },
    ));
    controls = controls.child(icon_button(
        &format!("stream-stats-toggle-{sid}"),
        &format!("stream-stats-toggle-{sid}-icon"),
        "Stats",
        &icons::STATS,
        theme::current_accent(0),
        UiAction::ToggleStreamStats(sid.clone()),
    ));
    controls = controls.child(icon_button(
        &format!("stream-focus-{sid}"),
        &format!("stream-focus-{sid}-icon"),
        "Focus",
        &icons::FOCUS,
        theme::current_accent(0),
        UiAction::FocusStream(sid.clone()),
    ));
    controls = controls.child(icon_button(
        &format!("stream-stop-{sid}"),
        &format!("stream-stop-{sid}-icon"),
        "Stop Watching",
        &icons::CLOSE,
        theme::current_accent(2),
        UiAction::StopWatchingStream(sid),
    ));
    tile.child(controls)
}

fn render_badges(stream: &VdoStreamInfoDto, metrics: Option<&VdoMetricsDto>, sid: &str) -> El {
    let t = theme::current_theme();
    let mut badges = row().gap(theme::current_space(tok::space::S1));
    if let Some(metrics) = metrics {
        badges = badges.child(badge(
            &format!("stream-resolution-{sid}"),
            format!(
                "{}x{} @ {:.0}fps",
                metrics.width,
                metrics.height,
                metrics.fps_centi as f32 / 100.0
            ),
            t.text_secondary,
            t.card,
        ));
    } else if let (Some(w), Some(h)) = (stream.width, stream.height) {
        badges = badges.child(badge(
            &format!("stream-resolution-{sid}"),
            format!("{w}x{h}"),
            t.text_secondary,
            t.card,
        ));
    }
    badges = badges.child(icon_badge(
        &format!("stream-audio-{sid}"),
        if stream.has_audio {
            "Desktop Audio"
        } else {
            "No Audio"
        },
        if stream.has_audio {
            &icons::VOLUME
        } else {
            &icons::VOLUME_OFF
        },
        t.text_secondary,
        t.card,
    ));
    if stream.password_protected {
        badges = badges.child(icon_badge(
            &format!("stream-lock-{sid}"),
            "Locked",
            &icons::LOCK,
            theme::current_accent(3),
            t.card,
        ));
    }
    if let Some(label) = &stream.publisher_name {
        badges = badges.child(line(
            &format!("stream-publisher-{sid}"),
            label.clone(),
            true,
        ));
    }
    badges
}

fn stats_overlay_text(
    stream: &VdoStreamInfoDto,
    metrics: Option<&VdoMetricsDto>,
    control: StreamControl,
) -> String {
    let codec = stream
        .video_codec
        .map(|c| format!("{c:?}"))
        .unwrap_or_else(|| "auto".to_owned());
    match metrics {
        Some(m) => format!(
            "{}x{} | {:.0} fps | {} kbps | RTT {} ms | {} | {} audio",
            m.width,
            m.height,
            m.fps_centi as f32 / 100.0,
            m.bitrate_kbps,
            m.rtt_ms,
            codec,
            if control.muted { "muted" } else { "on" }
        ),
        None => format!(
            "stats pending | {codec} | ICE {} | HW/SW decoder",
            m_state_label(stream)
        ),
    }
}

fn m_state_label(stream: &VdoStreamInfoDto) -> &'static str {
    match stream.state {
        emumble_core::VdoStreamStateDto::Announced => "announced",
        emumble_core::VdoStreamStateDto::Negotiating => "negotiating",
        emumble_core::VdoStreamStateDto::Active => "active",
        emumble_core::VdoStreamStateDto::Stopped => "stopped",
        emumble_core::VdoStreamStateDto::Failed => "failed",
    }
}
