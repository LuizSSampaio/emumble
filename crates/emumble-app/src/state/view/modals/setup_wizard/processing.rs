//! Echo, noise, gain processing and Opus quality page for the wizard.

use rune::tok;
use rune::{El, row};

use crate::state::view::modals::settings::controls::{choice_button, space, toggle_control_action};
use crate::state::{AppState, UiAction};

use super::{body, heading, section, setting_row};

pub(super) fn render(s: &AppState) -> El {
    let draft = &s.setup_wizard.draft;
    let mut aec_next = draft.clone();
    aec_next.audio.aec_enabled = !draft.audio.aec_enabled;
    let mut noise_next = draft.clone();
    noise_next.audio.noise_suppression_enabled = !draft.audio.noise_suppression_enabled;
    let mut agc_next = draft.clone();
    agc_next.audio.agc_enabled = !draft.audio.agc_enabled;
    let mut vbr_next = draft.clone();
    vbr_next.audio.opus_vbr = !draft.audio.opus_vbr;

    let mut bitrates = row()
        .key("setup-wizard-bitrate-options")
        .gap(space(tok::space::S1));
    for (bps, label, key) in [
        (24_000u32, "24 kbps", "24"),
        (40_000, "40 kbps", "40"),
        (64_000, "64 kbps", "64"),
        (96_000, "96 kbps", "96"),
    ] {
        let mut next = draft.clone();
        next.audio.opus_bitrate_bps = bps;
        bitrates = bitrates.child(choice_button(
            &format!("setup-wizard-bitrate-{key}"),
            label,
            draft.audio.opus_bitrate_bps == bps,
            UiAction::UpdateSetupWizardDraft(Box::new(next)),
        ));
    }

    body("processing")
        .child(heading(
            "processing",
            "Clean up your voice",
            "These processing features improve clarity and reduce background noise. The defaults work well for most microphones.",
        ))
        .child(section(
            "setup-wizard-processing-section",
            "Echo & noise processing",
            vec![
                setting_row(
                    "setup-wizard-aec-row",
                    "Echo cancellation",
                    "Remove speaker echo picked up by your microphone, especially when using speakers instead of headphones.",
                    toggle_control_action(
                        "setup-wizard-aec-toggle",
                        "Echo cancellation",
                        draft.audio.aec_enabled,
                        UiAction::UpdateSetupWizardDraft(Box::new(aec_next)),
                    ),
                ),
                setting_row(
                    "setup-wizard-noise-row",
                    "Noise suppression",
                    "Reduce steady background noise such as fans, keyboards, or street hum while you speak.",
                    toggle_control_action(
                        "setup-wizard-noise-toggle",
                        "Noise suppression",
                        draft.audio.noise_suppression_enabled,
                        UiAction::UpdateSetupWizardDraft(Box::new(noise_next)),
                    ),
                ),
                setting_row(
                    "setup-wizard-agc-row",
                    "Automatic gain control",
                    "Normalize your microphone loudness so quiet voices are easier to hear and loud voices do not clip.",
                    toggle_control_action(
                        "setup-wizard-agc-toggle",
                        "Automatic gain control",
                        draft.audio.agc_enabled,
                        UiAction::UpdateSetupWizardDraft(Box::new(agc_next)),
                    ),
                ),
            ],
        ))
        .child(section(
            "setup-wizard-quality-section",
            "Voice quality",
            vec![
                setting_row(
                    "setup-wizard-bitrate-row",
                    "Opus bitrate",
                    &format!(
                        "Current target: {} bps. Higher bitrates sound better but use more bandwidth.",
                        draft.audio.opus_bitrate_bps
                    ),
                    bitrates,
                ),
                setting_row(
                    "setup-wizard-vbr-row",
                    "Variable bitrate (VBR)",
                    "Use fewer bits during silence and simple speech while keeping quality when it matters.",
                    toggle_control_action(
                        "setup-wizard-vbr-toggle",
                        "Variable bitrate",
                        draft.audio.opus_vbr,
                        UiAction::UpdateSetupWizardDraft(Box::new(vbr_next)),
                    ),
                ),
            ],
        ))
}
