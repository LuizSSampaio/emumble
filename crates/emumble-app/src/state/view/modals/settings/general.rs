//! General app behavior and onboarding entry points.

use emumble_core::AppSettingsSnapshot;
use rune::El;

use super::super::super::super::{AppState, UiAction};
use super::controls::{Filter, secondary_button, section, setting_row, toggle_control};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    let mut out = Vec::new();
    if let Some(window) = section(
        "settings-tray-section",
        "Window & Tray",
        window_rows(&draft, filter),
    ) {
        out.push(window);
    }
    if let Some(setup) = section("settings-setup-section", "Setup", vec![setup_row(filter)]) {
        out.push(setup);
    }
    out
}

fn window_rows(draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let mut next = draft.clone();
    next.ui.minimize_to_tray_on_close = !draft.ui.minimize_to_tray_on_close;
    vec![setting_row(
        "settings-ui-minimize-tray",
        filter,
        "Minimize to tray on close",
        "Closing the window hides it while voice stays connected in the tray.",
        &["tray", "minimize", "close", "window", "background"],
        toggle_control(
            "settings-ui-minimize-tray-toggle",
            "Minimize to tray",
            draft.ui.minimize_to_tray_on_close,
            next,
        ),
    )]
}

fn setup_row(filter: &Filter) -> Option<El> {
    setting_row(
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
    )
}
