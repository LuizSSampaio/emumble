//! Collapsible microphone and speaker picker rows for the Audio Devices tab.

use emumble_core::{AppSettingsSnapshot, AudioDeviceDirectionDto, AudioDeviceDto};
use rune::tok::{self, type_};
use rune::{El, col, icon, row, text};

use super::super::super::super::super::{AppState, UiAction, theme};
use super::super::super::super::icons;
use super::super::controls::{Filter, secondary_button, setting_row, space};
use super::device_presentation::{
    DirectionCopy, audio_format, copy_for, device_name, picker_option, selection_description,
};

fn devices_for(app: &AppState, direction: AudioDeviceDirectionDto) -> &[AudioDeviceDto] {
    match direction {
        AudioDeviceDirectionDto::Input => &app.audio_inputs,
        AudioDeviceDirectionDto::Output => &app.audio_outputs,
    }
}

fn selected_id(draft: &AppSettingsSnapshot, direction: AudioDeviceDirectionDto) -> Option<String> {
    match direction {
        AudioDeviceDirectionDto::Input => draft.audio.input_device_id.clone(),
        AudioDeviceDirectionDto::Output => draft.audio.output_device_id.clone(),
    }
}

fn with_selected(
    draft: &AppSettingsSnapshot,
    direction: AudioDeviceDirectionDto,
    id: Option<String>,
) -> AppSettingsSnapshot {
    let mut next = draft.clone();
    match direction {
        AudioDeviceDirectionDto::Input => next.audio.input_device_id = id,
        AudioDeviceDirectionDto::Output => next.audio.output_device_id = id,
    }
    next
}

fn picker_toggle(copy: &DirectionCopy, direction: AudioDeviceDirectionDto, expanded: bool) -> El {
    let label = if expanded { "Close" } else { "Change" };
    secondary_button(
        &format!("settings-{}-picker-toggle", copy.key),
        label,
        UiAction::ToggleAudioDevicePicker(direction),
    )
    .checked(expanded)
    .label(format!("{label} {}", copy.label.to_lowercase()))
}

fn picker_panel(
    draft: &AppSettingsSnapshot,
    direction: AudioDeviceDirectionDto,
    copy: &DirectionCopy,
    devices: &[AudioDeviceDto],
    selected: Option<&str>,
) -> El {
    let t = theme::current_theme();
    let warning = theme::current_accent(3);
    let mut panel = col()
        .key(format!("settings-{}-picker", copy.key))
        .w_full()
        .gap(space(tok::space::S1))
        .padding(space(tok::space::S2))
        .radius(tok::radius::MD)
        .fill(t.bg)
        .border(1.0, t.card_border);
    let missing = selected.is_some_and(|id| !devices.iter().any(|device| device.id == id));
    if missing {
        panel = panel.child(
            row()
                .key(format!("settings-{}-unavailable", copy.key))
                .w_full()
                .gap(space(tok::space::S2))
                .items_center()
                .child(
                    icon(&icons::WARNING, 14.0)
                        .key(format!("settings-{}-unavailable-icon", copy.key))
                        .color(warning),
                )
                .child(
                    text(copy.unavailable.to_owned())
                        .key(format!("settings-{}-unavailable-text", copy.key))
                        .font(type_::LABEL)
                        .color(warning)
                        .wrap_anywhere(),
                ),
        );
    }
    panel = panel.child(picker_option(
        &format!("settings-{}-default", copy.key),
        "System default",
        copy.default_help,
        selected.is_none(),
        Some("Recommended"),
        UiAction::UpdateSettingsDraft(Box::new(with_selected(draft, direction, None))),
    ));
    if devices.is_empty() {
        return panel.child(
            text(copy.empty.to_owned())
                .key(format!("settings-{}-empty", copy.key))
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
            &format!("settings-{}-select-{}", copy.key, device.id),
            &title,
            &subtitle,
            is_selected,
            device.is_default.then_some("Default"),
            UiAction::UpdateSettingsDraft(Box::new(with_selected(
                draft,
                direction,
                Some(device.id.clone()),
            ))),
        ));
    }
    panel
}

fn picker_row(
    app: &AppState,
    draft: &AppSettingsSnapshot,
    filter: &Filter,
    direction: AudioDeviceDirectionDto,
) -> Option<El> {
    let copy = copy_for(direction);
    let devices = devices_for(app, direction);
    let selected = selected_id(draft, direction);
    let expanded = filter.is_active() || app.settings_panel.audio_picker == Some(direction);
    let mut keywords: Vec<&str> = copy.keywords.to_vec();
    keywords.extend(["device", "system default", "default", "recommended"]);
    keywords.push(copy.unavailable);
    for device in devices {
        keywords.push(device.name.as_str());
        keywords.push(device.id.as_str());
    }
    let description = selection_description(copy, devices, selected.as_deref(), direction);
    let base = setting_row(
        &format!("settings-{}-device", copy.key),
        filter,
        copy.label,
        &description,
        &keywords,
        picker_toggle(copy, direction, expanded),
    )?;
    if !expanded {
        return Some(base);
    }
    let panel = picker_panel(draft, direction, copy, devices, selected.as_deref());
    Some(
        col()
            .key(format!("settings-{}-device-group", copy.key))
            .w_full()
            .gap(space(tok::space::S2))
            .child(base)
            .child(panel),
    )
}

fn status_row(app: &AppState, filter: &Filter) -> Option<El> {
    let inputs = app.audio_inputs.len();
    let outputs = app.audio_outputs.len();
    let summary = format!(
        "{} {} and {} {} detected",
        inputs,
        if inputs == 1 {
            "microphone"
        } else {
            "microphones"
        },
        outputs,
        if outputs == 1 {
            "audio output"
        } else {
            "audio outputs"
        },
    );
    if !filter.matches(&[
        "available devices",
        "device status",
        "refresh devices",
        "microphones",
        "speakers",
        summary.as_str(),
    ]) {
        return None;
    }
    let t = theme::current_theme();
    Some(
        row()
            .key("settings-audio-device-status")
            .w_full()
            .gap(space(tok::space::S2))
            .items_center()
            .justify_between()
            .child(
                text(summary)
                    .key("settings-audio-device-counts")
                    .font(type_::LABEL)
                    .color(t.text_secondary),
            )
            .child(secondary_button(
                "settings-refresh-devices",
                "Refresh devices",
                UiAction::RefreshAudioDevices,
            )),
    )
}

pub(super) fn device_rows(
    app: &AppState,
    draft: &AppSettingsSnapshot,
    filter: &Filter,
) -> Vec<Option<El>> {
    vec![
        picker_row(app, draft, filter, AudioDeviceDirectionDto::Input),
        picker_row(app, draft, filter, AudioDeviceDirectionDto::Output),
        status_row(app, filter),
    ]
}
