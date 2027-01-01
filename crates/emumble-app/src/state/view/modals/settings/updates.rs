//! Automatic and manual GitHub Releases update sections for the Settings popup.

use emumble_core::AppSettingsSnapshot;
use emumble_core::{UpdatePhaseDto, UpdateStatusDto};
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};
use super::controls::{
    Filter, primary_button, secondary_button_enabled, section, setting_row, space, toggle_control,
};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    let mut out = Vec::new();
    if let Some(auto) = section(
        "settings-updates-auto-section",
        "Automatic Updates",
        auto_rows(&draft, filter),
    ) {
        out.push(auto);
    }
    if let Some(manual) = section(
        "settings-updates-manual-section",
        "Manual Update",
        manual_rows(s, &draft, filter),
    ) {
        out.push(manual);
    }
    out
}

fn auto_rows(draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let mut next = draft.clone();
    next.ui.auto_update = !draft.ui.auto_update;
    vec![setting_row(
        "settings-updates-auto",
        filter,
        "Check for updates automatically",
        "Opt in to checking GitHub Releases when emumble starts and installing newer versions for Linux or Windows.",
        &[
            "update",
            "updates",
            "auto",
            "automatic",
            "github",
            "release",
            "upgrade",
        ],
        toggle_control(
            "settings-updates-auto-toggle",
            "Automatic updates",
            draft.ui.auto_update,
            next,
        ),
    )]
}

fn manual_rows(s: &AppState, draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let status = &s.update_status;
    let description = if draft.ui.auto_update {
        format!(
            "Automatic updates are enabled. You can still check manually. Current version: {}.",
            status.current_version
        )
    } else {
        format!(
            "Automatic updates are disabled. Check manually for a newer release and install it if one exists. Current version: {}.",
            status.current_version
        )
    };
    let mut buttons = row()
        .key("settings-updates-actions")
        .gap(space(tok::space::S2))
        .items_center();
    let check_label = match status.phase {
        UpdatePhaseDto::Checking => "Checking...",
        UpdatePhaseDto::Failed => "Try Again",
        _ => "Check for Updates",
    };
    buttons = buttons.child(secondary_button_enabled(
        "settings-updates-check-button",
        check_label,
        UiAction::CheckForUpdates,
        !matches!(
            status.phase,
            UpdatePhaseDto::Checking | UpdatePhaseDto::Downloading
        ),
    ));
    if status.phase == UpdatePhaseDto::Available {
        let label = status
            .latest_version
            .as_deref()
            .map(|version| format!("Update to v{version}"))
            .unwrap_or_else(|| "Update Now".to_owned());
        buttons = buttons.child(primary_button(
            "settings-updates-install-button",
            &label,
            UiAction::InstallUpdate,
        ));
    }
    vec![
        setting_row(
            "settings-updates-manual",
            filter,
            "Check for a newer version",
            &description,
            &[
                "update", "updates", "manual", "check", "install", "version", "github",
            ],
            buttons,
        ),
        (filter.matches(&["update", "updates", "status", "version"])
            || status.phase != UpdatePhaseDto::Idle)
            .then(|| status_row(status)),
    ]
}

fn status_row(status: &UpdateStatusDto) -> El {
    let t = theme::current_theme();
    let message = status
        .message
        .clone()
        .unwrap_or_else(|| match status.phase {
            UpdatePhaseDto::Idle => "Not checked yet.".to_owned(),
            UpdatePhaseDto::Checking => "Checking GitHub Releases...".to_owned(),
            UpdatePhaseDto::UpToDate => "You are using the latest version.".to_owned(),
            UpdatePhaseDto::Available => "A newer version is available.".to_owned(),
            UpdatePhaseDto::Downloading => "Downloading the update...".to_owned(),
            UpdatePhaseDto::Installed => {
                "Update installed. Restart emumble to apply it.".to_owned()
            }
            UpdatePhaseDto::Failed => "Update check failed.".to_owned(),
        });
    let color = match status.phase {
        UpdatePhaseDto::Failed => theme::current_accent(2),
        UpdatePhaseDto::Installed | UpdatePhaseDto::UpToDate => theme::current_accent(4),
        UpdatePhaseDto::Available | UpdatePhaseDto::Downloading => theme::current_accent(3),
        _ => t.text_secondary,
    };
    row()
        .key("settings-updates-status-row")
        .w_full()
        .px(space(tok::space::S1))
        .py(space(tok::space::S1))
        .child(
            text(message)
                .key("settings-updates-status")
                .font(type_::LABEL)
                .color(color)
                .wrap_anywhere(),
        )
}
