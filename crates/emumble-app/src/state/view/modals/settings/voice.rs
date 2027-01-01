//! Voice transmission, PTT, VAD/DSP, and Opus sections for the Settings popup.

use emumble_core::config::TransmissionMode;
use rune::tok;
use rune::{El, row};

use super::super::super::super::{AppState, UiAction};
use super::controls::{
    Filter, secondary_button, secondary_button_enabled, section, setting_row, space,
    update_button_enabled, update_choice, value_text,
};

mod dsp;
mod opus;

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    let mode_label = match draft.audio.transmission_mode {
        TransmissionMode::PushToTalk => "Push-to-Talk",
        TransmissionMode::Vad => "Voice Activity",
        TransmissionMode::Continuous => "Continuous",
    };
    let mut out = Vec::new();
    if let Some(transmission) = section(
        "settings-transmission-section",
        "Transmission",
        vec![setting_row(
            "settings-transmission-modes",
            filter,
            "Activation mode",
            &format!("Currently active: {mode_label}. Choose how your microphone transmits."),
            &[
                "transmission",
                "mode",
                "push to talk",
                "ptt",
                "vad",
                "continuous",
            ],
            modes_control(&draft),
        )],
    ) {
        out.push(transmission);
    }
    if let Some(ptt) = section(
        "settings-ptt-section",
        "Push-to-Talk",
        ptt_rows(s, &draft, filter),
    ) {
        out.push(ptt);
    }
    if let Some(vad) = section(
        "settings-vad-section",
        "Voice Activity & Noise Processing",
        dsp::vad_rows(s, &draft, filter),
    ) {
        out.push(vad);
    }
    if let Some(opus) = section(
        "settings-opus-section",
        "Opus Encoding",
        opus::opus_rows(&draft, filter),
    ) {
        out.push(opus);
    }
    out
}

fn modes_control(draft: &emumble_core::AppSettingsSnapshot) -> El {
    let current = draft.audio.transmission_mode;
    let mut control = row()
        .key("settings-transmission-mode-options")
        .gap(space(tok::space::S1));
    for (label, value, key) in [
        ("Push-to-Talk", TransmissionMode::PushToTalk, "ptt"),
        ("Voice Activity", TransmissionMode::Vad, "vad"),
        ("Continuous", TransmissionMode::Continuous, "continuous"),
    ] {
        let mut next = draft.clone();
        next.audio.transmission_mode = value;
        control = control.child(update_choice(
            &format!("settings-mode-{key}"),
            label,
            current == value,
            next,
        ));
    }
    control
}

fn ptt_rows(
    s: &AppState,
    draft: &emumble_core::AppSettingsSnapshot,
    filter: &Filter,
) -> Vec<Option<El>> {
    let ptt_text = match (
        &draft.audio.ptt_shortcut,
        s.settings_panel.ptt_capture_active,
    ) {
        (_, true) => "Recording shortcut… press a key combination (Esc cancels)".to_owned(),
        (Some(shortcut), false) => format!("Hotkey: {shortcut}"),
        (None, false) => "Hotkey: not bound".to_owned(),
    };
    let lower = {
        let mut next = draft.clone();
        next.audio.ptt_release_delay_ms = draft.audio.ptt_release_delay_ms.saturating_sub(20);
        next
    };
    let higher = {
        let mut next = draft.clone();
        next.audio.ptt_release_delay_ms = draft
            .audio
            .ptt_release_delay_ms
            .saturating_add(20)
            .min(5000);
        next
    };
    let ptt_status = match &s.ptt_status {
        emumble_core::PttRegistrationStatusDto::Unbound => "Unbound",
        emumble_core::PttRegistrationStatusDto::PendingPortal { .. } => "Awaiting permission",
        emumble_core::PttRegistrationStatusDto::Active { global: true, .. } => "Global active",
        emumble_core::PttRegistrationStatusDto::Active { global: false, .. } => "In-window active",
        emumble_core::PttRegistrationStatusDto::PortalUnsupported { .. } => "In-window fallback",
        emumble_core::PttRegistrationStatusDto::PortalDenied { .. } => "Permission denied",
        emumble_core::PttRegistrationStatusDto::Error { .. } => "Registration error",
    };
    vec![
        setting_row(
            "settings-ptt-hotkey",
            filter,
            "PTT hotkey",
            &format!("{ptt_text} · Status: {ptt_status}"),
            &["ptt", "hotkey", "shortcut", "key", "push to talk"],
            row()
                .gap(space(tok::space::S1))
                .child(secondary_button(
                    "ptt-recorder-button",
                    if s.settings_panel.ptt_capture_active {
                        "Cancel Recording"
                    } else {
                        "Record Hotkey"
                    },
                    UiAction::TogglePttCapture,
                ))
                .child(secondary_button_enabled(
                    "settings-ptt-unbind",
                    "Unbind",
                    UiAction::CompletePttCapture(String::new()),
                    draft.audio.ptt_shortcut.is_some(),
                )),
        ),
        setting_row(
            "settings-ptt-release-delay",
            filter,
            "Release tail delay",
            "Keep transmitting briefly after releasing the PTT key to avoid clipped words.",
            &["ptt", "release", "delay", "tail", "hold"],
            row()
                .gap(space(tok::space::S1))
                .items_center()
                .child(update_button_enabled(
                    "settings-ptt-tail-down",
                    "−",
                    lower,
                    draft.audio.ptt_release_delay_ms > 0,
                ))
                .child(value_text(
                    "settings-ptt-release-delay-value",
                    format!("{} ms", draft.audio.ptt_release_delay_ms),
                ))
                .child(update_button_enabled(
                    "settings-ptt-tail-up",
                    "+",
                    higher,
                    draft.audio.ptt_release_delay_ms < 5_000,
                )),
        ),
    ]
}
