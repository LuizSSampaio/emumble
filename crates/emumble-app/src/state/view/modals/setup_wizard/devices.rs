//! Microphone, speaker, live meter, test tone, and volume page for the wizard.

use emumble_core::{AudioDeviceDirectionDto, AudioDeviceDto};
use rune::tok::{self, type_};
use rune::{El, col, icon, row, text};

use crate::state::view::icons;
use crate::state::view::modals::settings::audio::device_presentation::{
    DirectionCopy, audio_format, copy_for, device_name, picker_option, selection_description,
};
use crate::state::view::modals::settings::controls::{
    choice_button_enabled, secondary_button, space, value_text,
};
use crate::state::{AppState, UiAction, theme};

use super::{body, heading, section, setting_row};

pub(super) fn render(s: &AppState) -> El {
    let mut page = body("devices");
    page = page.child(heading(
        "devices",
        "Microphone & speakers",
        "Pick where emumble listens and plays. System default follows your computer's current audio setup and is recommended for most people.",
    ));
    page = page.child(section(
        "setup-wizard-devices-section",
        "Devices",
        vec![
            device_picker_row(s, AudioDeviceDirectionDto::Input),
            device_picker_row(s, AudioDeviceDirectionDto::Output),
        ],
    ));
    page = page.child(section(
        "setup-wizard-audio-test-section",
        "Test & volume",
        test_rows(s),
    ));
    page
}

fn test_rows(s: &AppState) -> Vec<El> {
    let draft = &s.setup_wizard.draft;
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
    let level = row()
        .key("setup-wizard-mic-level-controls")
        .gap(space(tok::space::S1))
        .items_center()
        .child(
            text(format!("{:.1} dBFS", s.audio_meter.input_dbfs()))
                .key("setup-wizard-mic-level-value")
                .font(type_::MONO_CAPTION.mono())
                .color(theme::current_theme().text),
        );
    let tone = row()
        .key("setup-wizard-test-tone-controls")
        .gap(space(tok::space::S1))
        .items_center()
        .child(secondary_button(
            "setup-wizard-test-tone",
            "Play test tone",
            UiAction::StartAudioPreview,
        ))
        .child(secondary_button(
            "setup-wizard-stop-tone",
            "Stop",
            UiAction::StopAudioPreview,
        ));
    let volume = row()
        .key("setup-wizard-volume-controls")
        .gap(space(tok::space::S1))
        .items_center()
        .child(choice_button_enabled(
            "setup-wizard-volume-down",
            "−",
            false,
            UiAction::UpdateSetupWizardDraft(Box::new(lower)),
            draft.audio.master_output_gain_millis > 0,
        ))
        .child(value_text(
            "setup-wizard-volume-value",
            format!(
                "{:.0}%",
                f32::from(draft.audio.master_output_gain_millis) / 10.0
            ),
        ))
        .child(choice_button_enabled(
            "setup-wizard-volume-up",
            "+",
            false,
            UiAction::UpdateSetupWizardDraft(Box::new(higher)),
            draft.audio.master_output_gain_millis < 2_000,
        ));
    let input_word = if s.audio_inputs.len() == 1 {
        "microphone"
    } else {
        "microphones"
    };
    let output_word = if s.audio_outputs.len() == 1 {
        "audio output"
    } else {
        "audio outputs"
    };
    vec![
        setting_row(
            "setup-wizard-mic-level",
            "Live microphone level",
            "Speak while watching this meter to confirm your microphone is picking you up.",
            level,
        ),
        setting_row(
            "setup-wizard-test-tone-row",
            "Speaker test tone",
            "Play a short local test tone to verify your speakers or headphones.",
            tone,
        ),
        setting_row(
            "setup-wizard-master-volume",
            "Master output volume",
            "Overall playback loudness for everyone you hear (0–200%).",
            volume,
        ),
        setting_row(
            "setup-wizard-refresh-devices",
            "Refresh device list",
            &format!(
                "{} {input_word} and {} {output_word} detected.",
                s.audio_inputs.len(),
                s.audio_outputs.len()
            ),
            secondary_button(
                "setup-wizard-refresh-devices-button",
                "Refresh devices",
                UiAction::RefreshAudioDevices,
            ),
        ),
    ]
}

fn devices_for(app: &AppState, direction: AudioDeviceDirectionDto) -> &[AudioDeviceDto] {
    match direction {
        AudioDeviceDirectionDto::Input => &app.audio_inputs,
        AudioDeviceDirectionDto::Output => &app.audio_outputs,
    }
}

fn selected_id(app: &AppState, direction: AudioDeviceDirectionDto) -> Option<&str> {
    match direction {
        AudioDeviceDirectionDto::Input => app.setup_wizard.draft.audio.input_device_id.as_deref(),
        AudioDeviceDirectionDto::Output => app.setup_wizard.draft.audio.output_device_id.as_deref(),
    }
}

fn device_picker_row(app: &AppState, direction: AudioDeviceDirectionDto) -> El {
    let copy = copy_for(direction);
    let devices = devices_for(app, direction);
    let selected = selected_id(app, direction);
    let expanded = app.setup_wizard.audio_picker == Some(direction);
    let label = if expanded { "Close" } else { "Change" };
    let toggle = secondary_button(
        &format!("setup-wizard-{}-picker-toggle", copy.key),
        label,
        UiAction::ToggleSetupWizardAudioPicker(direction),
    )
    .checked(expanded)
    .label(format!("{label} {}", copy.label.to_lowercase()));
    let description = selection_description(copy, devices, selected, direction);
    let base = setting_row(
        &format!("setup-wizard-{}-device", copy.key),
        copy.label,
        &description,
        toggle,
    );
    let mut group = col()
        .key(format!("setup-wizard-{}-device-group", copy.key))
        .w_full()
        .gap(space(tok::space::S2))
        .child(base);
    if expanded {
        group = group.child(device_panel(copy, devices, selected, direction));
    }
    group
}

fn device_panel(
    copy: &DirectionCopy,
    devices: &[AudioDeviceDto],
    selected: Option<&str>,
    direction: AudioDeviceDirectionDto,
) -> El {
    let t = theme::current_theme();
    let warning = theme::current_accent(3);
    let mut panel = col()
        .key(format!("setup-wizard-{}-picker", copy.key))
        .w_full()
        .gap(space(tok::space::S1))
        .padding(space(tok::space::S2))
        .radius(tok::radius::MD)
        .fill(t.bg)
        .border(1.0, t.card_border);
    if selected.is_some_and(|id| !devices.iter().any(|device| device.id == id)) {
        panel = panel.child(
            row()
                .key(format!("setup-wizard-{}-unavailable", copy.key))
                .w_full()
                .gap(space(tok::space::S2))
                .items_center()
                .child(
                    icon(&icons::WARNING, 14.0)
                        .key(format!("setup-wizard-{}-unavailable-icon", copy.key))
                        .color(warning),
                )
                .child(
                    text(copy.unavailable.to_owned())
                        .key(format!("setup-wizard-{}-unavailable-text", copy.key))
                        .font(type_::LABEL)
                        .color(warning)
                        .wrap_anywhere(),
                ),
        );
    }
    panel = panel.child(picker_option(
        &format!("setup-wizard-{}-default", copy.key),
        "System default",
        copy.default_help,
        selected.is_none(),
        Some("Recommended"),
        UiAction::SelectSetupWizardDevice {
            direction,
            device_id: None,
        },
    ));
    if devices.is_empty() {
        return panel.child(
            text(copy.empty.to_owned())
                .key(format!("setup-wizard-{}-empty", copy.key))
                .font(type_::LABEL)
                .color(t.text_secondary)
                .wrap_anywhere(),
        );
    }
    for device in devices {
        let is_selected = selected == Some(device.id.as_str());
        let title = device_name(device, direction);
        let subtitle = audio_format(device.sample_rate_hz, device.channels);
        panel = panel.child(picker_option(
            &format!("setup-wizard-{}-select-{}", copy.key, device.id),
            &title,
            &subtitle,
            is_selected,
            device.is_default.then_some("Default"),
            UiAction::SelectSetupWizardDevice {
                direction,
                device_id: Some(device.id.clone()),
            },
        ));
    }
    panel
}
