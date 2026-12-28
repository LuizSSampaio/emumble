//! Entry point for reopening the first-use setup wizard from Settings.

use rune::El;

use super::super::super::super::UiAction;
use super::controls::{Filter, secondary_button, section as section_card, setting_row};

pub(super) fn section(filter: &Filter) -> Option<El> {
    section_card(
        "settings-setup-section",
        "Setup",
        vec![setting_row(
            "settings-setup-wizard-row",
            filter,
            "Setup Wizard",
            "Walk through microphone, speakers, voice mode, echo/noise processing, and quality again.",
            &[
                "setup",
                "wizard",
                "guide",
                "onboarding",
                "first use",
                "microphone",
                "speakers",
                "voice",
            ],
            secondary_button(
                "settings-open-setup-wizard",
                "Open Setup Wizard",
                UiAction::OpenSetupWizard,
            ),
        )],
    )
}
