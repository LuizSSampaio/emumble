//! Bottom status bar: local mic VU meter, PTT/VAD state, and transport/RTT indicator.

use super::super::theme;
use emumble_core::{NoticeLevel, VoiceTransportKind};
use rune::tok::{self, type_};
use rune::{El, col, el, icon, row, text};

use super::super::AppState;
use super::icons;
use super::widgets::icon_badge;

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
            row()
                .gap(theme::current_space(tok::space::S1))
                .items_center()
                .child(
                    icon(
                        if s.self_muted {
                            &icons::MIC_OFF
                        } else {
                            &icons::MIC
                        },
                        14.0,
                    )
                    .key("status-mic-icon")
                    .color(if s.self_muted {
                        theme::current_accent(2)
                    } else if meter.transmitting {
                        theme::current_accent(4)
                    } else {
                        t.text_secondary
                    }),
                )
                .child(
                    text(format!("Mic {:.1} dBFS", meter.input_dbfs()))
                        .key("status-mic-label")
                        .font(type_::MONO_CAPTION.mono())
                        .color(t.text_secondary),
                ),
        )
        .child(vu)
        .child(icon_badge(
            "status-ptt-vad-badge",
            ptt_vad_label,
            &icons::SPEAKING,
            if meter.transmitting {
                theme::current_accent(4)
            } else {
                t.text_secondary
            },
            t.control_track,
        ))
        .child(icon_badge(
            "status-transport-rtt",
            format!("{transport} | {rtt}"),
            &icons::GLOBE,
            t.text_secondary,
            t.control_track,
        ));
    if s.self_muted {
        bar = bar.child(icon_badge(
            "status-self-muted",
            "Self Muted",
            &icons::MIC_OFF,
            theme::current_accent(2),
            t.control_track,
        ));
    }
    if s.self_deafened {
        bar = bar.child(icon_badge(
            "status-self-deafened",
            "Self Deafened",
            &icons::HEADPHONES_OFF,
            theme::current_accent(2),
            t.control_track,
        ));
    }
    let (latest, level) = s
        .notifications
        .last()
        .map(|(level, message)| {
            let prefix = match level {
                NoticeLevel::Info => "INFO",
                NoticeLevel::Warning => "WARN",
                NoticeLevel::Error => "ERROR",
            };
            (format!("{prefix}: {message}"), *level)
        })
        .unwrap_or_else(|| ("Ready".to_owned(), NoticeLevel::Info));
    let (notice_glyph, notice_color) = match level {
        NoticeLevel::Info => (&icons::INFO, t.text_secondary),
        NoticeLevel::Warning => (&icons::WARNING, theme::current_accent(3)),
        NoticeLevel::Error => (&icons::ERROR, theme::current_accent(2)),
    };
    bar.child(
        col().key("status-latest-notice").gap(2.0).child(
            row()
                .gap(4.0)
                .items_center()
                .child(
                    icon(notice_glyph, 12.0)
                        .key("status-notice-icon")
                        .color(notice_color),
                )
                .child(text(latest).font(type_::LABEL).color(t.text_secondary)),
        ),
    )
}
