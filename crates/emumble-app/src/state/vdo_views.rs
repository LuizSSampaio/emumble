//! Read-only VDO.ninja screen share and stream debug panel for `rune`.

use super::theme;
use emumble_core::{VdoSignalingStateDto, VdoStreamStateDto};
use rune::tok::{self, type_};
use rune::{El, col, text};

use super::AppState;

fn signaling_label(state: VdoSignalingStateDto) -> &'static str {
    match state {
        VdoSignalingStateDto::Disconnected => "Disconnected",
        VdoSignalingStateDto::Connecting => "Connecting",
        VdoSignalingStateDto::Connected => "Connected",
        VdoSignalingStateDto::Reconnecting => "Reconnecting",
        VdoSignalingStateDto::Disconnecting => "Disconnecting",
    }
}

/// Renders a strictly read-only VDO.ninja screen share and stream debug panel.
///
/// Returns `None` when VDO signaling is disconnected and no active, discovered, or
/// password-pending streams exist so headless baseline renders remain unaffected.
pub(super) fn render_vdo_summary(s: &AppState) -> Option<El> {
    let active_streams: Vec<_> = s
        .vdo_streams
        .values()
        .filter(|st| !matches!(st.state, VdoStreamStateDto::Stopped))
        .collect();
    let discovered_count: usize = s.vdo_channel_streams.values().map(Vec::len).sum();

    if s.vdo_signaling_state == VdoSignalingStateDto::Disconnected
        && active_streams.is_empty()
        && discovered_count == 0
        && s.vdo_password_prompt_stream.is_none()
    {
        return None;
    }

    let t = theme::current_theme();
    let mut card = col()
        .key("vdo-summary-card")
        .w_full()
        .min_w(0.0)
        .padding(theme::current_space(tok::space::S3))
        .gap(theme::current_space(tok::space::S1))
        .radius(tok::radius::MD)
        .clip_rounded(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            text("Screen Share & Stream Debug")
                .key("vdo-debug-title")
                .font(type_::SECTION)
                .color(t.text_secondary),
        )
        .child(
            text(format!(
                "VDO Signaling: {} | Active: {} | Discovered: {}",
                signaling_label(s.vdo_signaling_state),
                active_streams.len(),
                discovered_count
            ))
            .key("vdo-signaling-summary")
            .font(type_::LABEL)
            .color(t.text)
            .wrap_anywhere(),
        );

    for (idx, stream) in active_streams.iter().take(4).enumerate() {
        let codec_part = stream
            .video_codec
            .map_or_else(|| "auto".to_owned(), |codec| format!("{codec:?}"));
        let metrics_part = s
            .vdo_metrics
            .get(&stream.stream_id)
            .map_or_else(String::new, |m| {
                format!(
                    " | {} kbps {}x{} {} fps RTT {} ms loss {:.2}% ice {}",
                    m.bitrate_kbps,
                    m.width,
                    m.height,
                    m.fps_centi as f32 / 100.0,
                    m.rtt_ms,
                    m.packet_loss_bp as f32 / 100.0,
                    m.ice_state
                )
            });
        let frames_part = s
            .vdo_frames
            .get(&stream.stream_id)
            .map_or_else(String::new, |f| format!(" | frames {}", f.seq));
        card = card.child(
            text(format!(
                "  {} [{:?}/{:?} | {}{}]{} audio={}{}",
                stream.label,
                stream.role,
                stream.state,
                codec_part,
                if stream.password_protected {
                    " locked"
                } else {
                    ""
                },
                if stream.has_audio { "on" } else { "off" },
                metrics_part,
                frames_part
            ))
            .key(format!("vdo-active-stream-{idx}"))
            .font(type_::MONO_CAPTION.mono())
            .color(t.text_secondary)
            .wrap_anywhere(),
        );
    }

    if let Some(sid) = &s.vdo_password_prompt_stream {
        card = card.child(
            text(format!("Password required for stream: {sid}"))
                .key("vdo-password-prompt")
                .font(type_::LABEL)
                .color(theme::current_accent(3))
                .wrap_anywhere(),
        );
    }

    Some(super::view::attach_context_menu(
        card,
        super::ContextTarget::SummaryCard(super::SummaryCardKind::Vdo),
    ))
}
