//! Tabbed Settings modal: Audio Devices, Voice & DSP, Screen Share/VDO, Interface.

use emumble_core::config::TransmissionMode;
use rune::tok;
use rune::{El, col, row};

use super::super::super::{AppState, SettingsTab, UiAction};
use super::super::widgets::{badge, button, line, modal_shell};

mod audio;
mod tabs;

pub(super) fn render(s: &AppState) -> Option<El> {
    if !s.settings_panel.open {
        return None;
    }
    let panel = &s.settings_panel;
    let mut tabs = row().key("settings-tabs").gap(tok::space::S1);
    for tab in SettingsTab::ALL {
        tabs = tabs.child(button(
            &format!("settings-tab-{}", tab_key(tab)),
            tab.label(),
            UiAction::SelectSettingsTab(tab),
        ));
    }
    let body = match panel.tab {
        SettingsTab::AudioDevices => audio::audio_tab(s),
        SettingsTab::VoiceTransmission => voice_tab(s),
        SettingsTab::ScreenShare => tabs::screen_tab(s),
        SettingsTab::Interface => tabs::interface_tab(s),
    };
    let mut content = vec![
        tabs,
        col()
            .key("settings-tab-content")
            .w_full()
            .gap(4.0)
            .child(body),
    ];
    if let Some(err) = &panel.save_error {
        content.push(line("settings-save-error", err.clone(), false));
    }
    content.push(
        row()
            .key("settings-actions")
            .gap(tok::space::S1)
            .child(button(
                "settings-save-button",
                "Save Settings",
                UiAction::SaveSettings,
            ))
            .child(button(
                "settings-reset-button",
                "Reset",
                UiAction::ResetSettingsDraft,
            ))
            .child(button(
                "settings-close-button",
                "Close",
                UiAction::CloseSettings,
            )),
    );
    Some(modal_shell(
        "settings-modal",
        "Settings",
        content,
        UiAction::CloseSettings,
    ))
}

fn tab_key(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::AudioDevices => "audio-devices",
        SettingsTab::VoiceTransmission => "voice-transmission",
        SettingsTab::ScreenShare => "screen-share",
        SettingsTab::Interface => "interface",
    }
}

pub(super) fn update_button(
    key: &str,
    label: impl Into<String>,
    snapshot: emumble_core::AppSettingsSnapshot,
) -> El {
    button(key, label, UiAction::UpdateSettingsDraft(snapshot))
}

fn voice_tab(s: &AppState) -> El {
    let draft = s.settings_panel.draft.clone();
    let mode = draft.audio.transmission_mode;
    let mut modes = row().key("settings-transmission-modes").gap(tok::space::S1);
    for (label, value, key) in [
        ("Push-to-Talk", TransmissionMode::PushToTalk, "ptt"),
        ("Voice Activity", TransmissionMode::Vad, "vad"),
        ("Continuous", TransmissionMode::Continuous, "continuous"),
    ] {
        let mut next = draft.clone();
        next.audio.transmission_mode = value;
        modes = modes.child(update_button(&format!("settings-mode-{key}"), label, next));
    }
    let ptt_text = match (
        &draft.audio.ptt_shortcut,
        s.settings_panel.ptt_capture_active,
    ) {
        (_, true) => "Recording shortcut... press a key".to_owned(),
        (Some(shortcut), false) => format!("PTT Hotkey: {shortcut}"),
        (None, false) => "PTT Hotkey: not bound".to_owned(),
    };
    let mut ptt_lower = draft.clone();
    ptt_lower.audio.ptt_release_delay_ms = draft.audio.ptt_release_delay_ms.saturating_sub(20);
    let mut ptt_higher = draft.clone();
    ptt_higher.audio.ptt_release_delay_ms = draft
        .audio
        .ptt_release_delay_ms
        .saturating_add(20)
        .min(5000);
    let mut vad_lower = draft.clone();
    vad_lower.audio.vad_threshold_centi_db = draft.audio.vad_threshold_centi_db.saturating_sub(300);
    let mut vad_higher = draft.clone();
    vad_higher.audio.vad_threshold_centi_db = draft
        .audio
        .vad_threshold_centi_db
        .saturating_add(300)
        .min(0);
    let mut hold_lower = draft.clone();
    hold_lower.audio.vad_hold_ms = draft.audio.vad_hold_ms.saturating_sub(50);
    let mut hold_higher = draft.clone();
    hold_higher.audio.vad_hold_ms = draft.audio.vad_hold_ms.saturating_add(50).min(5000);

    let mut dsp = col()
        .key("settings-voice-dsp-tab")
        .gap(2.0)
        .child(modes)
        .child(badge(
            "settings-current-mode",
            format!("Active Mode: {mode:?}"),
            tabs::t_accent(),
            tok::theme(true).card,
        ))
        .child(
            row()
                .gap(tok::space::S1)
                .child(line("settings-ptt-hotkey", ptt_text, false))
                .child(button(
                    "ptt-recorder-button",
                    if s.settings_panel.ptt_capture_active {
                        "Cancel Recording"
                    } else {
                        "Record PTT Hotkey"
                    },
                    UiAction::TogglePttCapture,
                )),
        )
        .child(line(
            "settings-ptt-release-delay",
            format!("PTT Release Tail: {} ms", draft.audio.ptt_release_delay_ms),
            true,
        ))
        .child(
            row()
                .gap(tok::space::S1)
                .child(update_button("settings-ptt-tail-down", "-", ptt_lower))
                .child(update_button("settings-ptt-tail-up", "+", ptt_higher)),
        )
        .child(line(
            "settings-vad-meter",
            format!("Live Mic Input: {:.1} dBFS", s.audio_meter.input_dbfs()),
            false,
        ))
        .child(line(
            "settings-vad-threshold",
            format!(
                "VAD Threshold: {:.1} dB | Hold: {} ms",
                f32::from(draft.audio.vad_threshold_centi_db) / 100.0,
                draft.audio.vad_hold_ms
            ),
            true,
        ))
        .child(
            row()
                .gap(tok::space::S1)
                .child(update_button("settings-vad-threshold-down", "-", vad_lower))
                .child(update_button("settings-vad-threshold-up", "+", vad_higher))
                .child(update_button("settings-vad-hold-down", "-", hold_lower))
                .child(update_button("settings-vad-hold-up", "+", hold_higher)),
        );

    for (label, key, current, set) in [
        (
            "AEC3 (Echo Cancellation)",
            "aec",
            draft.audio.aec_enabled,
            0u8,
        ),
        (
            "Noise Suppression",
            "ns",
            draft.audio.noise_suppression_enabled,
            1,
        ),
        ("AGC", "agc", draft.audio.agc_enabled, 2),
    ] {
        let mut next = draft.clone();
        match set {
            0 => next.audio.aec_enabled = !current,
            1 => next.audio.noise_suppression_enabled = !current,
            _ => next.audio.agc_enabled = !current,
        }
        dsp = dsp.child(button(
            &format!("settings-toggle-{key}"),
            format!("{label}: {}", if current { "ON" } else { "OFF" }),
            UiAction::UpdateSettingsDraft(next),
        ));
    }

    let mut dsp = dsp.child(line(
        "settings-opus-preset",
        format!(
            "Opus: {} bps | {} ms frame | VBR {}",
            draft.audio.opus_bitrate_bps, draft.audio.opus_frame_ms, draft.audio.opus_vbr
        ),
        true,
    ));
    for (bps, label, key) in [
        (24_000u32, "24 kbps", "24"),
        (40_000, "40 kbps", "40"),
        (64_000, "64 kbps", "64"),
        (96_000, "96 kbps", "96"),
    ] {
        let mut next = draft.clone();
        next.audio.opus_bitrate_bps = bps;
        dsp = dsp.child(update_button(
            &format!("settings-opus-bitrate-{key}"),
            label,
            next,
        ));
    }
    for (ms, label, key) in [(10u16, "10 ms", "10"), (20, "20 ms", "20")] {
        let mut next = draft.clone();
        next.audio.opus_frame_ms = ms;
        dsp = dsp.child(update_button(
            &format!("settings-opus-frame-{key}"),
            label,
            next,
        ));
    }
    dsp
}
