//! Headless tests for the first-use setup wizard modal flow.

use emumble_app::state::{AppState, SetupWizardState, SetupWizardStep, UiAction};
use emumble_core::config::TransmissionMode;
use emumble_core::{AudioDeviceDirectionDto, AudioDeviceDto, BackendCommand};
use rune::Runtime;

use super::helpers::{click_key, element_keys, open_settings, shell_runtime};

const MIC_ID: &str = "alsa_input.pci-0000_00_1b.0.analog-stereo";
const USB_MIC_ID: &str = "usb-mic";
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

fn text_of(rt: &Runtime<AppState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .and_then(|el| el.text)
        .unwrap_or_default()
}

fn wizard_state() -> AppState {
    let mut state = AppState {
        audio_inputs: vec![
            device(
                MIC_ID,
                "Built-in Microphone",
                AudioDeviceDirectionDto::Input,
                true,
            ),
            device(
                USB_MIC_ID,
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
    };
    state.setup_wizard = SetupWizardState::opened_from(&state.settings);
    state
}

#[test]
fn wizard_flow_configures_devices_voice_processing_and_finishes() {
    let mut rt = shell_runtime(wizard_state());
    rt.frame(0.0);
    let keys = element_keys(&rt);
    for expected in [
        "setup-wizard-dialog",
        "setup-wizard-title",
        "setup-wizard-welcome-title",
        "setup-wizard-progress-welcome",
        "setup-wizard-next",
        "setup-wizard-skip",
    ] {
        assert!(keys.contains(expected), "missing {expected}");
    }

    click_key(&mut rt, "setup-wizard-next");
    assert_eq!(rt.state.setup_wizard.step, SetupWizardStep::Devices);
    let keys = element_keys(&rt);
    assert!(keys.contains("setup-wizard-devices-body"));
    assert!(keys.contains("setup-wizard-input-picker"));
    assert!(keys.contains(&format!("setup-wizard-input-select-{USB_MIC_ID}")));
    assert!(keys.contains("setup-wizard-mic-level-value"));
    assert!(keys.contains("setup-wizard-test-tone"));
    assert!(!keys.contains("setup-wizard-output-picker"));

    click_key(&mut rt, &format!("setup-wizard-input-select-{USB_MIC_ID}"));
    assert_eq!(
        rt.state.setup_wizard.draft.audio.input_device_id.as_deref(),
        Some(USB_MIC_ID)
    );
    assert_eq!(
        rt.state.setup_wizard.audio_picker,
        Some(AudioDeviceDirectionDto::Output)
    );
    let keys = element_keys(&rt);
    assert!(keys.contains("setup-wizard-output-picker"));
    click_key(&mut rt, &format!("setup-wizard-output-select-{SPEAKER_ID}"));
    assert_eq!(
        rt.state
            .setup_wizard
            .draft
            .audio
            .output_device_id
            .as_deref(),
        Some(SPEAKER_ID)
    );
    assert_eq!(rt.state.setup_wizard.audio_picker, None);
    click_key(&mut rt, "setup-wizard-volume-up");
    assert_eq!(
        rt.state.setup_wizard.draft.audio.master_output_gain_millis,
        1_050
    );

    click_key(&mut rt, "setup-wizard-next");
    assert_eq!(rt.state.setup_wizard.step, SetupWizardStep::Voice);
    let keys = element_keys(&rt);
    for mode in ["ptt", "vad", "continuous"] {
        assert!(keys.contains(&format!("setup-wizard-mode-{mode}")));
    }
    assert!(keys.contains("setup-wizard-ptt-hotkey"));
    click_key(&mut rt, "setup-wizard-mode-vad");
    assert_eq!(
        rt.state.setup_wizard.draft.audio.transmission_mode,
        TransmissionMode::Vad
    );
    let keys = element_keys(&rt);
    assert!(keys.contains("setup-wizard-vad-threshold"));
    assert!(keys.contains("setup-wizard-vad-threshold-value"));
    click_key(&mut rt, "setup-wizard-vad-threshold-up");
    assert_eq!(
        rt.state.setup_wizard.draft.audio.vad_threshold_centi_db,
        -3_700
    );

    click_key(&mut rt, "setup-wizard-next");
    assert_eq!(rt.state.setup_wizard.step, SetupWizardStep::Processing);
    let keys = element_keys(&rt);
    for toggle in [
        "setup-wizard-aec-toggle",
        "setup-wizard-noise-toggle",
        "setup-wizard-agc-toggle",
        "setup-wizard-bitrate-64",
        "setup-wizard-vbr-toggle",
    ] {
        assert!(keys.contains(toggle), "missing {toggle}");
    }
    click_key(&mut rt, "setup-wizard-aec-toggle");
    click_key(&mut rt, "setup-wizard-noise-toggle");
    click_key(&mut rt, "setup-wizard-bitrate-64");
    click_key(&mut rt, "setup-wizard-vbr-toggle");
    let draft = &rt.state.setup_wizard.draft.audio;
    assert!(!draft.aec_enabled);
    assert!(!draft.noise_suppression_enabled);
    assert!(draft.agc_enabled);
    assert_eq!(draft.opus_bitrate_bps, 64_000);
    assert!(!draft.opus_vbr);

    click_key(&mut rt, "setup-wizard-next");
    assert_eq!(rt.state.setup_wizard.step, SetupWizardStep::Finish);
    assert_eq!(
        text_of(&rt, "setup-wizard-summary-microphone"),
        "USB Studio Mic"
    );
    assert_eq!(
        text_of(&rt, "setup-wizard-summary-speakers"),
        "Built-in Speakers"
    );
    assert_eq!(
        text_of(&rt, "setup-wizard-summary-voice-mode"),
        "Voice Activity"
    );
    assert_eq!(text_of(&rt, "setup-wizard-summary-echo"), "Off");
    assert_eq!(text_of(&rt, "setup-wizard-summary-noise"), "Off");
    assert_eq!(text_of(&rt, "setup-wizard-summary-gain"), "On");
    assert_eq!(
        text_of(&rt, "setup-wizard-summary-quality"),
        "64 kbps · VBR off"
    );
    assert_eq!(text_of(&rt, "setup-wizard-summary-volume"), "105%");

    click_key(&mut rt, "setup-wizard-finish");
    assert!(!rt.state.setup_wizard.open);
    assert!(rt.state.settings.ui.setup_wizard_completed);
    assert_eq!(
        rt.state.settings.audio.input_device_id.as_deref(),
        Some(USB_MIC_ID)
    );
    assert_eq!(
        rt.state.settings.audio.output_device_id.as_deref(),
        Some(SPEAKER_ID)
    );
    assert_eq!(rt.state.settings.audio.master_output_gain_millis, 1_050);
    assert_eq!(rt.state.settings_panel.draft, rt.state.settings);
    let commands = rt.state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::ApplySettings(snapshot)
            if snapshot.ui.setup_wizard_completed
                && snapshot.audio.input_device_id.as_deref() == Some(USB_MIC_ID)
                && !snapshot.audio.aec_enabled
    )));
    assert!(
        rt.state
            .notifications
            .iter()
            .any(|(_, message)| message.contains("Setup complete"))
    );
}

#[test]
fn wizard_skip_saves_completion_without_applying_draft_changes() {
    let mut state = wizard_state();
    state.setup_wizard.draft.audio.input_device_id = Some(USB_MIC_ID.to_owned());
    state.setup_wizard.draft.audio.aec_enabled = false;

    assert!(state.dispatch(UiAction::SetupWizardSkip));
    assert!(!state.setup_wizard.open);
    assert!(state.settings.ui.setup_wizard_completed);
    assert!(state.settings.audio.input_device_id.is_none());
    assert!(state.settings.audio.aec_enabled);
    let commands = state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::ApplySettings(snapshot)
            if snapshot.ui.setup_wizard_completed
                && snapshot.audio.input_device_id.is_none()
                && snapshot.audio.aec_enabled
    )));
}

#[test]
fn wizard_close_keeps_first_use_state_and_can_reopen_from_settings() {
    let mut rt = shell_runtime(wizard_state());
    rt.frame(0.0);
    assert!(!element_keys(&rt).contains("setup-wizard-back"));
    click_key(&mut rt, "setup-wizard-next");
    assert_eq!(rt.state.setup_wizard.step, SetupWizardStep::Devices);
    click_key(&mut rt, "setup-wizard-back");
    assert_eq!(rt.state.setup_wizard.step, SetupWizardStep::Welcome);
    rt.state.dispatch(UiAction::CloseSetupWizard);
    assert!(!rt.state.setup_wizard.open);
    assert!(!rt.state.settings.ui.setup_wizard_completed);

    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    click_key(&mut rt, "settings-tab-interface");
    rt.state.settings_panel.search.set("setup wizard");
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("settings-setup-section"));
    assert!(keys.contains("settings-open-setup-wizard"));
    click_key(&mut rt, "settings-open-setup-wizard");
    assert!(rt.state.setup_wizard.open);
    assert!(!rt.state.settings_panel.open);
    assert_eq!(rt.state.setup_wizard.step, SetupWizardStep::Welcome);
}
