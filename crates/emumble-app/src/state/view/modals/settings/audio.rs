//! Audio Devices and output-level sections for the Settings popup.

use emumble_core::AppSettingsSnapshot;
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};
use super::controls::{Filter, section, setting_row, space, update_button_enabled};

mod device_picker;
pub(crate) mod device_presentation;

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    let mut out = Vec::new();
    if let Some(devices) = section(
        "settings-audio-devices-section",
        "Input & Output Devices",
        device_picker::device_rows(s, &draft, filter),
    ) {
        out.push(devices);
    }
    if let Some(output) = section(
        "settings-audio-output-section",
        "Output & Monitoring",
        output_rows(s, &draft, filter),
    ) {
        out.push(output);
    }
    out
}

fn output_rows(_s: &AppState, draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let lower = {
        let mut next = draft.clone();
        next.audio.master_output_gain_millis =
            draft.audio.master_output_gain_millis.saturating_sub(50);
        next
    };
    let higher = {
        let mut next = draft.clone();
        next.audio.master_output_gain_millis = draft
            .audio
            .master_output_gain_millis
            .saturating_add(50)
            .min(2000);
        next
    };
    let t = theme::current_theme();
    vec![
        setting_row(
            "settings-master-volume",
            filter,
            "Master output volume",
            "Overall playback loudness for all speakers (0–200%).",
            &["volume", "gain", "master", "output", "loudness"],
            row()
                .key("settings-master-volume-controls")
                .gap(space(tok::space::S1))
                .items_center()
                .child(update_button_enabled(
                    "settings-volume-down",
                    "−",
                    lower,
                    draft.audio.master_output_gain_millis > 0,
                ))
                .child(
                    text(format!(
                        "{:.0}%",
                        f32::from(draft.audio.master_output_gain_millis) / 10.0
                    ))
                    .key("settings-master-volume-value")
                    .font(type_::MONO_CAPTION.mono())
                    .color(t.text),
                )
                .child(update_button_enabled(
                    "settings-volume-up",
                    "+",
                    higher,
                    draft.audio.master_output_gain_millis < 2_000,
                )),
        ),
        setting_row(
            "settings-loopback-section",
            filter,
            "Test tone / loopback",
            "Play a local preview to verify capture and playback devices.",
            &["preview", "loopback", "test tone", "monitor"],
            row()
                .key("settings-loopback-buttons")
                .gap(space(tok::space::S1))
                .child(super::controls::secondary_button(
                    "settings-loopback-started",
                    "Start Preview",
                    UiAction::StartAudioPreview,
                ))
                .child(super::controls::secondary_button(
                    "settings-loopback-stop",
                    "Stop Preview",
                    UiAction::StopAudioPreview,
                )),
        ),
    ]
}
