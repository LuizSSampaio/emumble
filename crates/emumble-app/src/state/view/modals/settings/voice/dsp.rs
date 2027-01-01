//! VAD, DSP toggles, and noise-processing rows for the Settings popup.

use rune::tok;
use rune::{El, row};

use super::super::super::super::super::AppState;
use super::super::controls::{
    Filter, setting_row, space, toggle_control, update_button_enabled, value_text,
};

pub(super) fn vad_rows(
    s: &AppState,
    draft: &emumble_core::AppSettingsSnapshot,
    filter: &Filter,
) -> Vec<Option<El>> {
    let threshold_lower = {
        let mut next = draft.clone();
        next.audio.vad_threshold_centi_db = draft
            .audio
            .vad_threshold_centi_db
            .saturating_sub(300)
            .max(-9600);
        next
    };
    let threshold_higher = {
        let mut next = draft.clone();
        next.audio.vad_threshold_centi_db =
            (draft.audio.vad_threshold_centi_db.saturating_add(300)).min(0);
        next
    };
    let hold_lower = {
        let mut next = draft.clone();
        next.audio.vad_hold_ms = draft.audio.vad_hold_ms.saturating_sub(50);
        next
    };
    let hold_higher = {
        let mut next = draft.clone();
        next.audio.vad_hold_ms = draft.audio.vad_hold_ms.saturating_add(50).min(5000);
        next
    };
    let attack_lower = {
        let mut next = draft.clone();
        next.audio.vad_attack_ms = draft.audio.vad_attack_ms.saturating_sub(10);
        next
    };
    let attack_higher = {
        let mut next = draft.clone();
        next.audio.vad_attack_ms = draft.audio.vad_attack_ms.saturating_add(10).min(500);
        next
    };
    let on_off = |next: emumble_core::AppSettingsSnapshot| next;
    let mut aec_next = draft.clone();
    aec_next.audio.aec_enabled = !draft.audio.aec_enabled;
    let mut ns_next = draft.clone();
    ns_next.audio.noise_suppression_enabled = !draft.audio.noise_suppression_enabled;
    let mut agc_next = draft.clone();
    agc_next.audio.agc_enabled = !draft.audio.agc_enabled;
    vec![
        setting_row(
            "settings-vad-threshold",
            filter,
            "VAD threshold",
            &format!(
                "Live input: {:.1} dBFS · Trigger level {:.1} dB",
                s.audio_meter.input_dbfs(),
                f32::from(draft.audio.vad_threshold_centi_db) / 100.0
            ),
            &["vad", "threshold", "level", "voice activity", "mic"],
            row()
                .gap(space(tok::space::S1))
                .items_center()
                .child(update_button_enabled(
                    "settings-vad-threshold-down",
                    "−",
                    threshold_lower,
                    draft.audio.vad_threshold_centi_db > -9_600,
                ))
                .child(value_text(
                    "settings-vad-threshold-value",
                    format!(
                        "{:.1} dB",
                        f32::from(draft.audio.vad_threshold_centi_db) / 100.0
                    ),
                ))
                .child(update_button_enabled(
                    "settings-vad-threshold-up",
                    "+",
                    threshold_higher,
                    draft.audio.vad_threshold_centi_db < 0,
                )),
        ),
        setting_row(
            "settings-vad-hold",
            filter,
            "VAD hold time",
            "How long transmission stays open after speech stops.",
            &["vad", "hold", "hangover", "voice activity"],
            row()
                .gap(space(tok::space::S1))
                .items_center()
                .child(update_button_enabled(
                    "settings-vad-hold-down",
                    "−",
                    hold_lower,
                    draft.audio.vad_hold_ms > 0,
                ))
                .child(value_text(
                    "settings-vad-hold-value",
                    format!("{} ms", draft.audio.vad_hold_ms),
                ))
                .child(update_button_enabled(
                    "settings-vad-hold-up",
                    "+",
                    hold_higher,
                    draft.audio.vad_hold_ms < 5_000,
                )),
        ),
        setting_row(
            "settings-vad-attack",
            filter,
            "VAD attack time",
            "Ramp-in time after speech crosses the threshold.",
            &["vad", "attack", "ramp", "voice activity"],
            row()
                .gap(space(tok::space::S1))
                .items_center()
                .child(update_button_enabled(
                    "settings-vad-attack-down",
                    "−",
                    attack_lower,
                    draft.audio.vad_attack_ms > 0,
                ))
                .child(value_text(
                    "settings-vad-attack-value",
                    format!("{} ms", draft.audio.vad_attack_ms),
                ))
                .child(update_button_enabled(
                    "settings-vad-attack-up",
                    "+",
                    attack_higher,
                    draft.audio.vad_attack_ms < 500,
                )),
        ),
        setting_row(
            "settings-toggle-aec-row",
            filter,
            "Echo cancellation (AEC3)",
            "Remove speaker echo picked up by the microphone.",
            &["aec", "echo", "cancellation", "dsp"],
            toggle_control(
                "settings-toggle-aec",
                "AEC",
                draft.audio.aec_enabled,
                on_off(aec_next),
            ),
        ),
        setting_row(
            "settings-toggle-ns-row",
            filter,
            "Noise suppression",
            "Reduce steady background noise while speaking.",
            &["noise", "suppression", "ns", "dsp"],
            toggle_control(
                "settings-toggle-ns",
                "Noise suppression",
                draft.audio.noise_suppression_enabled,
                on_off(ns_next),
            ),
        ),
        setting_row(
            "settings-toggle-agc-row",
            filter,
            "Automatic gain control",
            "Normalize microphone loudness automatically.",
            &["agc", "gain", "automatic", "dsp"],
            toggle_control(
                "settings-toggle-agc",
                "AGC",
                draft.audio.agc_enabled,
                on_off(agc_next),
            ),
        ),
    ]
}
