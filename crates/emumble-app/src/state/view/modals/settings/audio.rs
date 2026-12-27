//! Audio Devices and output-level sections for the Settings popup.

use emumble_core::AppSettingsSnapshot;
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};
use super::controls::{Filter, section, setting_row, space, update_button, update_choice};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    let mut out = Vec::new();
    if let Some(devices) = section(
        "settings-audio-devices-section",
        "Input & Output Devices",
        device_rows(s, &draft, filter),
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

fn device_rows(s: &AppState, draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let input = draft
        .audio
        .input_device_id
        .clone()
        .unwrap_or_else(|| "System default".to_owned());
    let output = draft
        .audio
        .output_device_id
        .clone()
        .unwrap_or_else(|| "System default".to_owned());
    let mut rows = vec![setting_row(
        "settings-input-device",
        filter,
        "Input device",
        &format!("Microphone: {input}"),
        &["microphone", "capture", "audio input", "device"],
        row()
            .gap(space(tok::space::S1))
            .child(update_choice(
                "settings-input-default",
                "System Default",
                draft.audio.input_device_id.is_none(),
                {
                    let mut next = draft.clone();
                    next.audio.input_device_id = None;
                    next
                },
            ))
            .child(super::controls::secondary_button(
                "settings-refresh-devices",
                "Refresh",
                UiAction::RefreshAudioDevices,
            )),
    )];
    for device in &s.audio_inputs {
        let selected = draft.audio.input_device_id.as_deref() == Some(device.id.as_str());
        let mut next = draft.clone();
        next.audio.input_device_id = Some(device.id.clone());
        rows.push(setting_row(
            &format!("settings-input-select-{}-row", device.id),
            filter,
            &format!("Input: {}", device.name),
            &format!(
                "{} Hz · {} ch · {}",
                device.sample_rate_hz, device.channels, device.id
            ),
            &["microphone", "capture", "audio input", device.name.as_str()],
            update_choice(
                &format!("settings-input-select-{}", device.id),
                if selected { "Selected" } else { "Use" },
                selected,
                next,
            ),
        ));
    }
    rows.push(setting_row(
        "settings-output-device",
        filter,
        "Output device",
        &format!("Speakers: {output}"),
        &["speaker", "playback", "audio output", "device"],
        update_choice(
            "settings-output-default",
            "System Default",
            draft.audio.output_device_id.is_none(),
            {
                let mut next = draft.clone();
                next.audio.output_device_id = None;
                next
            },
        ),
    ));
    for device in &s.audio_outputs {
        let selected = draft.audio.output_device_id.as_deref() == Some(device.id.as_str());
        let mut next = draft.clone();
        next.audio.output_device_id = Some(device.id.clone());
        rows.push(setting_row(
            &format!("settings-output-select-{}-row", device.id),
            filter,
            &format!("Output: {}", device.name),
            &format!(
                "{} Hz · {} ch · {}",
                device.sample_rate_hz, device.channels, device.id
            ),
            &["speaker", "playback", "audio output", device.name.as_str()],
            update_choice(
                &format!("settings-output-select-{}", device.id),
                if selected { "Selected" } else { "Use" },
                selected,
                next,
            ),
        ));
    }
    rows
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
                .child(update_button("settings-volume-down", "−", lower))
                .child(
                    text(format!(
                        "{:.0}%",
                        f32::from(draft.audio.master_output_gain_millis) / 10.0
                    ))
                    .key("settings-master-volume-value")
                    .font(type_::MONO_CAPTION.mono())
                    .color(t.text),
                )
                .child(update_button("settings-volume-up", "+", higher)),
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
