//! Headless tests for the friendly audio device pickers in Settings.

use emumble_app::state::{AppState, UiAction};
use emumble_core::{AudioDeviceDirectionDto, AudioDeviceDto};
use rune::{ElementInfo, Key, KeyEvent, Runtime};

use super::helpers::{click_key, element_keys, open_settings, shell_runtime};

const MIC_ID: &str = "alsa_input.pci-0000_00_1b.0.analog-stereo";
const SPEAKER_ID: &str = "alsa_output.pci-0000_00_1b.0.analog-stereo";

fn device(
    id: &str,
    name: &str,
    direction: AudioDeviceDirectionDto,
    is_default: bool,
) -> AudioDeviceDto {
    AudioDeviceDto {
        id: id.to_owned(),
        name: name.to_owned(),
        direction,
        is_default,
        sample_rate_hz: 48_000,
        channels: 2,
    }
}

fn element<'a>(elements: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    elements
        .iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn has_live_key(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|el| el.key.as_deref() == Some(key) && !el.exiting)
}

fn text_of(rt: &Runtime<AppState>, key: &str) -> String {
    let elements = rt.elements();
    let el = element(&elements, key);
    el.text.clone().unwrap_or_default()
}

fn sample_state() -> AppState {
    AppState {
        audio_inputs: vec![
            device(
                MIC_ID,
                "Built-in Microphone",
                AudioDeviceDirectionDto::Input,
                true,
            ),
            device(
                "usb-mic",
                "USB Studio Mic",
                AudioDeviceDirectionDto::Input,
                false,
            ),
        ],
        audio_outputs: vec![device(
            SPEAKER_ID,
            "Built-in Speakers",
            AudioDeviceDirectionDto::Output,
            true,
        )],
        ..AppState::default()
    }
}

#[test]
fn device_pickers_collapse_by_default_and_summarize_friendly_names() {
    let mut state = sample_state();
    state.settings.audio.input_device_id = Some(MIC_ID.to_owned());
    let mut rt = shell_runtime(state);
    open_settings(&mut rt);

    let keys = element_keys(&rt);
    for expected in [
        "settings-input-device",
        "settings-input-picker-toggle",
        "settings-output-device",
        "settings-output-picker-toggle",
        "settings-refresh-devices",
        "settings-audio-device-status",
    ] {
        assert!(keys.contains(expected), "missing {expected}");
    }
    assert!(!keys.contains("settings-input-picker"));
    assert!(!keys.contains("settings-output-picker"));
    assert!(!keys.contains(&format!("settings-input-select-{MIC_ID}")));

    let input_desc = text_of(&rt, "settings-input-device-description");
    assert!(input_desc.contains("Built-in Microphone"), "{input_desc}");
    assert!(
        input_desc.contains("current system default"),
        "{input_desc}"
    );
    assert!(!input_desc.contains(MIC_ID), "{input_desc}");
    let output_desc = text_of(&rt, "settings-output-device-description");
    assert!(output_desc.contains("System default"), "{output_desc}");
    assert_eq!(
        text_of(&rt, "settings-audio-device-counts"),
        "2 microphones and 1 audio output detected"
    );
}

#[test]
fn opening_picker_shows_friendly_options_and_selection_closes_it() {
    let mut rt = shell_runtime(sample_state());
    open_settings(&mut rt);

    click_key(&mut rt, "settings-input-picker-toggle");
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-input-picker"));
    assert!(keys.contains("settings-input-default"));
    assert!(keys.contains("settings-input-select-usb-mic"));
    assert!(!keys.contains("settings-input-select-usb-mic-badge"));
    assert_eq!(
        text_of(&rt, "settings-input-select-usb-mic-title"),
        "USB Studio Mic"
    );
    assert_eq!(
        text_of(&rt, "settings-input-select-usb-mic-description"),
        "Stereo · 48 kHz"
    );
    assert!(
        keys.contains(&format!("settings-input-select-{MIC_ID}-badge")),
        "default microphone should be marked"
    );
    let elements = rt.elements();
    let visible_text: String = elements
        .iter()
        .flat_map(|el| [el.text.clone(), el.label.clone()].into_iter().flatten())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!visible_text.contains(MIC_ID), "{visible_text}");

    click_key(&mut rt, "settings-input-select-usb-mic");
    assert_eq!(
        rt.state
            .settings_panel
            .draft
            .audio
            .input_device_id
            .as_deref(),
        Some("usb-mic")
    );
    assert_eq!(rt.state.settings_panel.audio_picker, None);
    assert!(!has_live_key(&rt, "settings-input-picker"));

    click_key(&mut rt, "settings-output-picker-toggle");
    assert!(
        element_keys(&rt)
            .contains("settings-output-select-alsa_output.pci-0000_00_1b.0.analog-stereo")
    );
    click_key(
        &mut rt,
        "settings-output-select-alsa_output.pci-0000_00_1b.0.analog-stereo",
    );
    assert_eq!(
        rt.state
            .settings_panel
            .draft
            .audio
            .output_device_id
            .as_deref(),
        Some(SPEAKER_ID)
    );
    assert!(!has_live_key(&rt, "settings-output-picker"));
}

#[test]
fn missing_and_empty_devices_are_explained_without_raw_ids() {
    let mut state = sample_state();
    state.audio_inputs.clear();
    state.settings.audio.input_device_id = Some("missing-device-id".to_owned());
    let mut rt = shell_runtime(state);
    open_settings(&mut rt);

    assert_eq!(
        text_of(&rt, "settings-input-device-description"),
        "Saved device unavailable"
    );
    click_key(&mut rt, "settings-input-picker-toggle");
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-input-unavailable"));
    assert!(keys.contains("settings-input-empty"));
    assert!(keys.contains("settings-input-default"));
    let unavailable = text_of(&rt, "settings-input-unavailable-text");
    assert!(unavailable.contains("isn't connected"), "{unavailable}");
    let empty = text_of(&rt, "settings-input-empty");
    assert!(empty.contains("No microphones found"), "{empty}");
    let raw_id_visible = rt.elements().iter().any(|el| {
        [el.text.as_deref(), el.label.as_deref()]
            .into_iter()
            .flatten()
            .any(|value| value.contains("missing-device-id"))
    });
    assert!(!raw_id_visible, "raw device id should not be shown");

    click_key(&mut rt, "settings-input-default");
    assert_eq!(rt.state.settings_panel.draft.audio.input_device_id, None);
    assert_eq!(
        text_of(&rt, "settings-input-device-description"),
        "System default · Recommended · follows your computer's default microphone."
    );
}

#[test]
fn searching_for_a_device_expands_matching_picker_options() {
    let mut rt = shell_runtime(sample_state());
    open_settings(&mut rt);

    let search = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("settings-search-input"))
        .expect("search input");
    let [sx, sy, sw, sh] = search.rect;
    rt.pointer_down(sx + sw * 0.5, sy + sh * 0.5);
    rt.pointer_up(sx + sw * 0.5, sy + sh * 0.5);
    rt.frame(0.0);
    rt.key(KeyEvent::from(Key::Text("studio".into())));
    rt.frame(0.0);

    let keys = element_keys(&rt);
    assert!(keys.contains("settings-input-picker"));
    assert!(keys.contains("settings-input-select-usb-mic"));
    assert!(!keys.contains("settings-output-picker"));

    click_key(&mut rt, "settings-input-select-usb-mic");
    assert_eq!(
        rt.state
            .settings_panel
            .draft
            .audio
            .input_device_id
            .as_deref(),
        Some("usb-mic")
    );
}

#[test]
fn picker_transient_state_resets_when_dismissed_or_saved() {
    let mut state = sample_state();
    let mut rt = shell_runtime(state.clone());
    open_settings(&mut rt);
    click_key(&mut rt, "settings-input-picker-toggle");
    assert_eq!(
        rt.state.settings_panel.audio_picker,
        Some(AudioDeviceDirectionDto::Input)
    );
    assert!(rt.state.dispatch(UiAction::SelectSettingsTab(
        emumble_app::state::SettingsTab::VoiceTransmission
    )));
    assert_eq!(rt.state.settings_panel.audio_picker, None);

    state.settings_panel.open = true;
    state.settings_panel.audio_picker = Some(AudioDeviceDirectionDto::Output);
    assert!(state.dispatch(UiAction::CloseSettings));
    assert_eq!(state.settings_panel.audio_picker, None);
}
