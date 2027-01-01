//! Final review page summarizing the wizard choices before saving.

use emumble_core::AudioDeviceDirectionDto;
use emumble_core::config::TransmissionMode;
use rune::tok::type_;
use rune::{El, row, text};

use crate::state::view::modals::settings::audio::device_presentation::{
    copy_for, device_name, selection_description,
};
use crate::state::view::modals::settings::controls::space;
use crate::state::{AppState, theme};

use super::{body, heading, section};

pub(super) fn render(s: &AppState) -> El {
    let draft = &s.setup_wizard.draft;
    let voice = match draft.audio.transmission_mode {
        TransmissionMode::PushToTalk => match &draft.audio.ptt_shortcut {
            Some(shortcut) => format!("Push-to-Talk ({shortcut})"),
            None => "Push-to-Talk (hotkey not bound)".to_owned(),
        },
        TransmissionMode::Vad => "Voice Activity".to_owned(),
        TransmissionMode::Continuous => "Continuous".to_owned(),
    };
    let quality = format!(
        "{} kbps · VBR {}",
        draft.audio.opus_bitrate_bps / 1_000,
        if draft.audio.opus_vbr { "on" } else { "off" }
    );
    let rows = vec![
        summary_row(
            "microphone",
            "Microphone",
            device_summary(s, AudioDeviceDirectionDto::Input),
        ),
        summary_row(
            "speakers",
            "Speakers & headphones",
            device_summary(s, AudioDeviceDirectionDto::Output),
        ),
        summary_row("voice-mode", "Voice mode", voice),
        summary_row("echo", "Echo cancellation", on_off(draft.audio.aec_enabled)),
        summary_row(
            "noise",
            "Noise suppression",
            on_off(draft.audio.noise_suppression_enabled),
        ),
        summary_row(
            "gain",
            "Automatic gain control",
            on_off(draft.audio.agc_enabled),
        ),
        summary_row("quality", "Voice quality", quality),
        summary_row(
            "volume",
            "Master output volume",
            format!(
                "{:.0}%",
                f32::from(draft.audio.master_output_gain_millis) / 10.0
            ),
        ),
    ];
    body("summary")
        .child(heading(
            "summary",
            "Ready to talk",
            "Review your setup below. Press Finish Setup to save these settings, or go Back to adjust anything.",
        ))
        .child(section("setup-wizard-summary-section", "Your setup", rows))
}

fn summary_row(key: &str, label: &str, value: String) -> El {
    let t = theme::current_theme();
    row()
        .key(format!("setup-wizard-summary-{key}-row"))
        .w_full()
        .gap(space(12.0))
        .items_center()
        .justify_between()
        .child(
            text(label.to_owned())
                .key(format!("setup-wizard-summary-{key}-label"))
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(
            text(value)
                .key(format!("setup-wizard-summary-{key}"))
                .font(type_::LABEL)
                .color(t.text)
                .wrap_anywhere(),
        )
}

fn device_summary(s: &AppState, direction: AudioDeviceDirectionDto) -> String {
    let draft = &s.setup_wizard.draft;
    let selected = match direction {
        AudioDeviceDirectionDto::Input => draft.audio.input_device_id.as_deref(),
        AudioDeviceDirectionDto::Output => draft.audio.output_device_id.as_deref(),
    };
    if selected.is_none() {
        return "System default".to_owned();
    }
    let devices = match direction {
        AudioDeviceDirectionDto::Input => &s.audio_inputs,
        AudioDeviceDirectionDto::Output => &s.audio_outputs,
    };
    let description = selection_description(copy_for(direction), devices, selected, direction);
    if description == "Saved device unavailable" {
        return description;
    }
    devices
        .iter()
        .find(|device| Some(device.id.as_str()) == selected)
        .map(|device| device_name(device, direction))
        .unwrap_or(description)
}

fn on_off(value: bool) -> String {
    if value { "On" } else { "Off" }.to_owned()
}
