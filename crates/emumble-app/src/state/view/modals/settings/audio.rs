//! Audio Devices tab of the Settings modal.

use rune::tok;
use rune::{El, col, row};

use super::super::super::super::{AppState, UiAction};
use super::super::super::widgets::{button, line};
use super::update_button;

pub(super) fn audio_tab(s: &AppState) -> El {
    let draft = s.settings_panel.draft.clone();
    let input = draft
        .audio
        .input_device_id
        .clone()
        .unwrap_or_else(|| "Default Input".to_owned());
    let output = draft
        .audio
        .output_device_id
        .clone()
        .unwrap_or_else(|| "Default Output".to_owned());
    let mut devices = col()
        .key("settings-audio-devices-tab")
        .gap(2.0)
        .child(line(
            "settings-input-device",
            format!("Input Device: {input}"),
            false,
        ))
        .child(line(
            "settings-output-device",
            format!("Output Device: {output}"),
            false,
        ));
    for device in s.audio_inputs.iter().take(6) {
        let mut next = draft.clone();
        next.audio.input_device_id = Some(device.id.clone());
        devices = devices.child(update_button(
            &format!("settings-input-select-{}", device.id),
            format!("Use Input: {}", device.name),
            next,
        ));
    }
    for device in s.audio_outputs.iter().take(6) {
        let mut next = draft.clone();
        next.audio.output_device_id = Some(device.id.clone());
        devices = devices.child(update_button(
            &format!("settings-output-select-{}", device.id),
            format!("Use Output: {}", device.name),
            next,
        ));
    }
    let mut lower = draft.clone();
    lower.audio.master_output_gain_millis =
        draft.audio.master_output_gain_millis.saturating_sub(50);
    let mut higher = draft.clone();
    higher.audio.master_output_gain_millis = draft
        .audio
        .master_output_gain_millis
        .saturating_add(50)
        .min(2000);
    devices
        .child(line(
            "settings-master-volume",
            format!(
                "Master Output Volume: {:.0}%",
                f32::from(draft.audio.master_output_gain_millis) / 10.0
            ),
            false,
        ))
        .child(
            row()
                .key("settings-master-volume-controls")
                .gap(tok::space::S1)
                .child(update_button("settings-volume-down", "-", lower))
                .child(update_button("settings-volume-up", "+", higher)),
        )
        .child(
            row()
                .key("settings-loopback-buttons")
                .gap(tok::space::S1)
                .child(button(
                    "settings-loopback-started",
                    "Test Tone / Loopback",
                    UiAction::StartAudioPreview,
                ))
                .child(button(
                    "settings-loopback-stop",
                    "Stop Preview",
                    UiAction::StopAudioPreview,
                )),
        )
}
