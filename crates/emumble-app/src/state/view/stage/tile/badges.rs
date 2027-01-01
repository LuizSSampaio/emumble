//! Stream tile resolution badge and stats overlay formatting helpers.

use emumble_core::{VdoMetricsDto, VdoStreamInfoDto, VdoStreamStateDto};
use rune::tok;
use rune::{El, row};

use super::super::super::icons;
use super::super::super::widgets::{badge, icon_badge, line};
use crate::state::VdoFrameInfo;
use crate::state::models::StreamControl;
use crate::state::theme;

pub(super) fn effective_dims(
    stream: &VdoStreamInfoDto,
    metrics: Option<&VdoMetricsDto>,
    frame_meta: Option<&VdoFrameInfo>,
    presented_dims: Option<(u32, u32)>,
) -> Option<(u32, u32)> {
    if let Some(m) = metrics
        && m.width > 0
        && m.height > 0
    {
        return Some((m.width, m.height));
    }
    if let Some(f) = frame_meta
        && f.width > 0
        && f.height > 0
    {
        return Some((f.width, f.height));
    }
    if let (Some(w), Some(h)) = (stream.width, stream.height)
        && w > 0
        && h > 0
    {
        return Some((w, h));
    }
    presented_dims.filter(|&(w, h)| w > 0 && h > 0)
}

pub(super) fn render_badges(
    stream: &VdoStreamInfoDto,
    metrics: Option<&VdoMetricsDto>,
    dims: Option<(u32, u32)>,
    sid: &str,
) -> El {
    let t = theme::current_theme();
    let mut badges = row().gap(theme::current_space(tok::space::S1));
    if let Some((w, h)) = dims {
        let label = match metrics {
            Some(m) => format!("{w}x{h} @ {:.0}fps", m.fps_centi as f32 / 100.0),
            None => format!("{w}x{h}"),
        };
        badges = badges.child(badge(
            &format!("stream-resolution-{sid}"),
            label,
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

pub(super) fn stats_overlay_text(
    stream: &VdoStreamInfoDto,
    metrics: Option<&VdoMetricsDto>,
    dims: Option<(u32, u32)>,
    control: StreamControl,
) -> String {
    let codec = stream
        .video_codec
        .map(|c| format!("{c:?}"))
        .unwrap_or_else(|| "auto".to_owned());
    match metrics {
        Some(m) => {
            let (w, h) = dims.unwrap_or((m.width, m.height));
            format!(
                "{w}x{h} | {:.0} fps | {} kbps | RTT {} ms | {} | {} audio",
                m.fps_centi as f32 / 100.0,
                m.bitrate_kbps,
                m.rtt_ms,
                codec,
                if control.muted { "muted" } else { "on" }
            )
        }
        None => format!(
            "stats pending | {codec} | ICE {} | HW/SW decoder",
            state_label(stream)
        ),
    }
}

fn state_label(stream: &VdoStreamInfoDto) -> &'static str {
    match stream.state {
        VdoStreamStateDto::Announced => "announced",
        VdoStreamStateDto::Negotiating => "negotiating",
        VdoStreamStateDto::Active => "active",
        VdoStreamStateDto::Stopped => "stopped",
        VdoStreamStateDto::Failed => "failed",
    }
}
