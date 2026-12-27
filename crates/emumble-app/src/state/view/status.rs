//! Bottom status bar: local mic VU meter, PTT/VAD state, and transport/RTT indicator.

use super::super::theme;
use emumble_core::{NoticeLevel, VoiceTransportKind};
use rune::tok::{self, type_};
use rune::{El, col, el, row, text};

use super::super::AppState;
use super::widgets::badge;

pub(super) fn render(s: &AppState) -> El {
    let t = theme::current_theme();
    let meter = &s.audio_meter;
    let frac = (f32::from(meter.input_rms_bp.min(10_000)) / 10_000.0).clamp(0.0, 1.0);
    let mut vu = row()
        .key("status-mic-meter")
        .h(8.0)
        .min_w(120.0)
        .grow(1.0)
        .radius(4.0)
        .fill(t.control_track);
    if frac > 0.0 {
        vu = vu.child(
            el().h(8.0)
                .grow(frac.max(0.02))
                .radius(4.0)
                .fill(if meter.transmitting {
                    theme::current_accent(4)
                } else {
                    theme::current_accent(0)
                }),
        );
        if frac < 1.0 {
            vu = vu.child(el().h(8.0).grow(1.0 - frac));
        }
    }

    let ptt_vad_label = if meter.vad_open && meter.ptt_active {
        "VAD OPEN + PTT"
    } else if meter.vad_open {
        "VAD OPEN"
    } else if meter.ptt_active {
        "PTT HELD"
    } else {
        "PTT/VAD IDLE"
    };

    let transport = match s.voice_transport {
        Some(VoiceTransportKind::Udp) => "UDP",
        Some(VoiceTransportKind::TcpTunnel) => "TCP Tunnel",
        None => "No Voice Transport",
    };
    let rtt = s
        .voice_metrics
        .as_ref()
        .and_then(|metrics| metrics.rtt_ms)
        .map_or_else(|| "RTT n/a".to_owned(), |ms| format!("RTT {ms} ms"));

    let mut bar = row()
        .key("bottom-status-bar")
        .w_full()
        .gap(theme::current_space(tok::space::S2))
        .items_center()
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            text(format!("Mic {:.1} dBFS", meter.input_dbfs()))
                .key("status-mic-label")
                .font(type_::MONO_CAPTION.mono())
                .color(t.text_secondary),
        )
        .child(vu)
        .child(badge(
            "status-ptt-vad-badge",
            ptt_vad_label,
            if meter.transmitting {
                theme::current_accent(4)
            } else {
                t.text_secondary
            },
            t.control_track,
        ))
        .child(badge(
            "status-transport-rtt",
            format!("{transport} | {rtt}"),
            t.text_secondary,
            t.control_track,
        ));
    if s.self_muted {
        bar = bar.child(badge(
            "status-self-muted",
            "Self Muted",
            theme::current_accent(3),
            t.control_track,
        ));
    }
    if s.self_deafened {
        bar = bar.child(badge(
            "status-self-deafened",
            "Self Deafened",
            theme::current_accent(3),
            t.control_track,
        ));
    }
    let latest = s
        .notifications
        .last()
        .map(|(level, message)| {
            let prefix = match level {
                NoticeLevel::Info => "INFO",
                NoticeLevel::Warning => "WARN",
                NoticeLevel::Error => "ERROR",
            };
            format!("{prefix}: {message}")
        })
        .unwrap_or_else(|| "Ready".to_owned());
    bar.child(
        col()
            .key("status-latest-notice")
            .gap(2.0)
            .child(text(latest).font(type_::LABEL).color(t.text_secondary)),
    )
}
