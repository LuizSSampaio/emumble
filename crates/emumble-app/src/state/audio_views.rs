//! Pure `rune` audio metering, PTT status, health, and mixer speaker summary card.

use emumble_core::PttRegistrationStatusDto;
use rune::tok::{self, type_};
use rune::{El, col, el, row, text};

use super::AppState;

fn ptt_status_summary(status: &PttRegistrationStatusDto) -> (String, bool) {
    match status {
        PttRegistrationStatusDto::Unbound => ("PTT: Unbound".to_owned(), false),
        PttRegistrationStatusDto::PendingPortal { shortcut } => (
            format!("PTT: Awaiting portal permission ({shortcut})"),
            false,
        ),
        PttRegistrationStatusDto::Active { shortcut, global } => (
            format!(
                "PTT: {} ({shortcut})",
                if *global { "Global" } else { "In-Window" }
            ),
            false,
        ),
        PttRegistrationStatusDto::PortalUnsupported { shortcut, reason } => (
            format!("PTT Fallback (in-window): {shortcut} — portal unsupported ({reason})"),
            true,
        ),
        PttRegistrationStatusDto::PortalDenied { shortcut, reason } => (
            format!("PTT Fallback (in-window): {shortcut} — portal denied ({reason})"),
            true,
        ),
        PttRegistrationStatusDto::Error { shortcut, reason } => (
            format!("PTT Fallback (in-window): {shortcut} — {reason}"),
            true,
        ),
    }
}

fn meter_bar(key: &'static str, level_bp: u16, fill_color: rune::Color, t: &tok::Theme) -> El {
    let mut track = row()
        .key(key)
        .w_full()
        .h(6.0)
        .radius(3.0)
        .fill(t.control_track);
    if level_bp > 0 {
        let frac = (f32::from(level_bp.min(10_000)) / 10_000.0).clamp(0.02, 1.0);
        track = track.child(el().h(6.0).grow(frac).radius(3.0).fill(fill_color));
        if frac < 1.0 {
            track = track.child(el().h(6.0).grow(1.0 - frac));
        }
    }
    track
}

/// Renders live audio input/output level meters, VAD/PTT state, PTT portal status,
/// audio engine health, and per-speaker mixer telemetry.
pub(super) fn render_audio_panel(s: &AppState) -> El {
    let t = tok::theme(true);
    let meter = &s.audio_meter;

    let (gate_label, gate_color) = if meter.transmitting {
        ("TX", tok::accent(4, true))
    } else if meter.vad_open {
        ("VAD OPEN", tok::accent(0, true))
    } else if meter.ptt_active {
        ("PTT HELD", tok::accent(0, true))
    } else {
        ("IDLE", t.text_secondary)
    };

    let header = row()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            text("Audio & Voice")
                .font(type_::SECTION)
                .color(t.text_secondary),
        )
        .child(
            row()
                .key("audio-tx-badge")
                .px(tok::space::S2)
                .py(tok::space::S1)
                .radius(tok::radius::SM)
                .fill(t.control_track)
                .border(1.0, gate_color)
                .child(text(gate_label).font(type_::LABEL).color(gate_color)),
        );

    let in_text = format!(
        "Mic: {:.1} dBFS (RMS {:.0}% / Peak {:.0}%)",
        meter.input_dbfs(),
        meter.input_rms() * 100.0,
        meter.input_peak() * 100.0
    );
    let out_text = format!(
        "Out: RMS {:.0}% / Peak {:.0}%{}",
        meter.output_rms() * 100.0,
        meter.output_peak() * 100.0,
        if meter.limiter_engaged {
            " [LIMITER]"
        } else {
            ""
        }
    );

    let mut card = col()
        .key("audio-panel-card")
        .w_full()
        .padding(tok::space::S3)
        .gap(tok::space::S1)
        .radius(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(header)
        .child(
            text(in_text)
                .key("audio-input-meter-label")
                .font(type_::LABEL)
                .color(t.text)
                .wrap(),
        )
        .child(meter_bar(
            "audio-input-meter-bar",
            meter.input_rms_bp,
            if meter.transmitting {
                tok::accent(4, true)
            } else {
                tok::accent(0, true)
            },
            &t,
        ))
        .child(
            text(out_text)
                .key("audio-output-meter-label")
                .font(type_::LABEL)
                .color(t.text_secondary)
                .wrap(),
        )
        .child(meter_bar(
            "audio-output-meter-bar",
            meter.output_rms_bp,
            tok::accent(0, true),
            &t,
        ));

    let (ptt_line, ptt_warn) = ptt_status_summary(&s.ptt_status);
    card = card.child(
        text(ptt_line)
            .key("audio-ptt-status")
            .font(type_::LABEL)
            .color(if ptt_warn {
                tok::accent(3, true)
            } else {
                t.text_secondary
            })
            .wrap(),
    );

    let device_line = format!(
        "Devices: {} in / {} out",
        s.audio_inputs.len(),
        s.audio_outputs.len()
    );
    card = card.child(
        text(device_line)
            .key("audio-device-counts")
            .font(type_::LABEL)
            .color(t.text_secondary),
    );

    if let Some(health) = &s.audio_health {
        let status_txt = if health.degraded {
            format!(
                "Audio Health: Degraded ({})",
                health.last_error.as_deref().unwrap_or("device error")
            )
        } else if health.running {
            format!(
                "Audio Health: Running (cap={} pb={} ur={} or={})",
                health.capture_active,
                health.playback_active,
                health.underrun_count,
                health.overrun_count
            )
        } else {
            "Audio Health: Stopped".to_owned()
        };
        card = card.child(
            text(status_txt)
                .key("audio-health-summary")
                .font(type_::LABEL)
                .color(if health.degraded {
                    tok::accent(3, true)
                } else {
                    t.text_secondary
                })
                .wrap(),
        );
    }

    if let Some(mixer) = &s.audio_mixer {
        let mixer_line = format!(
            "Mixer: master {:.0}% | self_mute={} | self_deaf={} | speakers={}",
            f32::from(mixer.master_gain_millis) / 10.0,
            mixer.self_muted,
            mixer.self_deafened,
            mixer.speakers.len()
        );
        card = card.child(
            text(mixer_line)
                .key("audio-mixer-summary")
                .font(type_::LABEL)
                .color(t.text_secondary)
                .wrap(),
        );
        for (idx, spk) in mixer.speakers.iter().take(6).enumerate() {
            let spk_line = format!(
                "  {} [{}] gain={:.0}% rms={:.0}%{}",
                spk.user,
                if spk.speaking { "SPK" } else { "idle" },
                f32::from(spk.gain_millis) / 10.0,
                f32::from(spk.rms_bp) / 100.0,
                if spk.muted { " MUTED" } else { "" }
            );
            card = card.child(
                text(spk_line)
                    .key(format!("audio-speaker-{idx}"))
                    .font(type_::MONO_CAPTION.mono())
                    .color(if spk.speaking {
                        tok::accent(4, true)
                    } else {
                        t.text_secondary
                    })
                    .wrap(),
            );
        }
    }

    card
}
