//! Friendly labels, metadata, and option rows for the audio device picker.

use emumble_core::{AppSettingsSnapshot, AudioDeviceDirectionDto, AudioDeviceDto};
use rune::tok::{self, type_};
use rune::{El, col, icon, row, text};

use super::super::super::super::super::{AppState, UiAction, theme};
use super::super::super::super::icons;
use super::super::super::super::widgets::badge;
use super::super::controls::space;

pub(super) struct DirectionCopy {
    pub(super) key: &'static str,
    pub(super) label: &'static str,
    pub(super) default_help: &'static str,
    pub(super) empty: &'static str,
    pub(super) unavailable: &'static str,
    pub(super) keywords: &'static [&'static str],
}

const INPUT_COPY: DirectionCopy = DirectionCopy {
    key: "input",
    label: "Microphone",
    default_help: "Recommended · follows your computer's default microphone.",
    empty: "No microphones found. Connect a microphone, then refresh the list.",
    unavailable: "Your saved microphone isn't connected. Choose System default or pick another device.",
    keywords: &["microphone", "mic", "capture", "audio input", "input"],
};

const OUTPUT_COPY: DirectionCopy = DirectionCopy {
    key: "output",
    label: "Speakers & headphones",
    default_help: "Recommended · follows your computer's default speakers or headphones.",
    empty: "No speakers or headphones found. Connect an audio device, then refresh the list.",
    unavailable: "Your saved audio output isn't connected. Choose System default or pick another device.",
    keywords: &[
        "speaker",
        "speakers",
        "headphones",
        "playback",
        "audio output",
        "output",
    ],
};

pub(super) fn copy_for(direction: AudioDeviceDirectionDto) -> &'static DirectionCopy {
    match direction {
        AudioDeviceDirectionDto::Input => &INPUT_COPY,
        AudioDeviceDirectionDto::Output => &OUTPUT_COPY,
    }
}

pub(super) fn device_name(device: &AudioDeviceDto, direction: AudioDeviceDirectionDto) -> String {
    let name = device.name.trim();
    if name.is_empty() || name == device.id {
        match direction {
            AudioDeviceDirectionDto::Input => "Unnamed microphone".to_owned(),
            AudioDeviceDirectionDto::Output => "Unnamed speaker output".to_owned(),
        }
    } else {
        name.to_owned()
    }
}

pub(super) fn audio_format(sample_rate_hz: u32, channels: u16) -> String {
    let mut parts = Vec::new();
    match channels {
        0 => {}
        1 => parts.push("Mono".to_owned()),
        2 => parts.push("Stereo".to_owned()),
        count => parts.push(format!("{count} channels")),
    }
    if sample_rate_hz > 0 {
        if sample_rate_hz.is_multiple_of(1_000) {
            parts.push(format!("{} kHz", sample_rate_hz / 1_000));
        } else {
            parts.push(format!("{:.1} kHz", sample_rate_hz as f32 / 1_000.0));
        }
    }
    if parts.is_empty() {
        "Audio device".to_owned()
    } else {
        parts.join(" · ")
    }
}

pub(super) fn selection_description(
    copy: &DirectionCopy,
    devices: &[AudioDeviceDto],
    selected: Option<&str>,
    direction: AudioDeviceDirectionDto,
) -> String {
    let Some(id) = selected else {
        return format!("System default · {}", copy.default_help);
    };
    match devices.iter().find(|device| device.id == id) {
        Some(device) => {
            let suffix = if device.is_default {
                " (current system default)"
            } else {
                ""
            };
            format!("Selected: {}{suffix}", device_name(device, direction))
        }
        None => "Saved device unavailable".to_owned(),
    }
}

pub(super) fn picker_option(
    key: &str,
    title: &str,
    subtitle: &str,
    selected: bool,
    badge_label: Option<&str>,
    next: AppSettingsSnapshot,
) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let state = if selected { "Selected" } else { "Not selected" };
    let mut option = row()
        .key(key.to_owned())
        .role("radio")
        .label(format!("{title}. {subtitle} {state}"))
        .checked(selected)
        .focusable(true)
        .w_full()
        .gap(space(tok::space::S2))
        .items_center()
        .padding(space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(if selected {
            accent.alpha(0.14)
        } else {
            t.control_track
        })
        .border(1.0, if selected { accent } else { t.card_border })
        .hover(t.hover)
        .press(t.press)
        .on_press(move |s: &mut AppState| {
            s.dispatch(UiAction::UpdateSettingsDraft(Box::new(next.clone())));
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(title.to_owned())
                        .key(format!("{key}-title"))
                        .font(type_::LABEL)
                        .color(t.text),
                )
                .child(
                    text(subtitle.to_owned())
                        .key(format!("{key}-description"))
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .wrap(),
                ),
        );
    if let Some(label) = badge_label {
        option = option.child(badge(
            &format!("{key}-badge"),
            label,
            accent,
            accent.alpha(0.14),
        ));
    }
    if selected {
        option = option.child(
            icon(&icons::CHECK, 14.0)
                .key(format!("{key}-check"))
                .color(accent),
        );
    }
    option
}
