//! Certificates, diagnostics, and developer-oriented Settings sections.

use emumble_core::AppSettingsSnapshot;
use rune::El;

use super::super::super::super::{AppState, UiAction};
use super::controls::{Filter, secondary_button, section, setting_row, toggle_control};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    let mut out = Vec::new();
    if let Some(certificates) = section(
        "settings-certificates-section",
        "Certificates & Security",
        certificate_rows(&draft, filter),
    ) {
        out.push(certificates);
    }
    if let Some(advanced) = section(
        "settings-advanced-section",
        "Diagnostics & Debug Panels",
        advanced_rows(&draft, filter),
    ) {
        out.push(advanced);
    }
    out
}

fn certificate_rows(_draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    vec![setting_row(
        "settings-client-certificates",
        filter,
        "Client certificates",
        "Manage client certificate identities for mutual TLS authentication (generate, import .p12/.pem, export).",
        &[
            "certificates",
            "certificate",
            "client",
            "identity",
            "tls",
            "mtls",
            "security",
            "p12",
            "pem",
            "advanced",
        ],
        secondary_button(
            "settings-certificates-button",
            "Certificates",
            UiAction::OpenIdentityManager,
        ),
    )]
}

fn advanced_rows(draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let mut summary_next = draft.clone();
    summary_next.ui.show_mumble_session_summary = !draft.ui.show_mumble_session_summary;
    let mut audio_next = draft.clone();
    audio_next.ui.show_audio_voice_panel = !draft.ui.show_audio_voice_panel;
    let mut vdo_next = draft.clone();
    vdo_next.ui.show_vdo_debug_panel = !draft.ui.show_vdo_debug_panel;
    let mut advanced_share_next = draft.clone();
    advanced_share_next.ui.show_advanced_screen_share = !draft.ui.show_advanced_screen_share;
    vec![
        setting_row(
            "settings-ui-show-advanced-screen-share",
            filter,
            "Show advanced screen share options",
            "Show encoder, custom bitrate, relay, password, browser link, and stream stats controls.",
            &[
                "advanced", "vdo", "screen", "share", "encoder", "bitrate", "stats", "relay",
            ],
            toggle_control(
                "settings-ui-show-advanced-screen-share-toggle",
                "Advanced screen share options",
                draft.ui.show_advanced_screen_share,
                advanced_share_next,
            ),
        ),
        setting_row(
            "settings-ui-show-mumble-summary",
            filter,
            "Show Mumble session summary",
            "Debug / advanced: show the read-only Mumble Session Summary diagnostic card in the workspace.",
            &[
                "debug",
                "advanced",
                "mumble",
                "session",
                "summary",
                "diagnostic",
                "panel",
            ],
            toggle_control(
                "settings-ui-show-mumble-summary-toggle",
                "Mumble session summary",
                draft.ui.show_mumble_session_summary,
                summary_next,
            ),
        ),
        setting_row(
            "settings-ui-show-audio-voice",
            filter,
            "Show Audio & Voice panel",
            "Debug / advanced: show the live Audio & Voice metering and diagnostics card in the workspace.",
            &[
                "debug",
                "advanced",
                "audio",
                "voice",
                "meter",
                "ptt",
                "diagnostic",
                "panel",
            ],
            toggle_control(
                "settings-ui-show-audio-voice-toggle",
                "Audio & Voice panel",
                draft.ui.show_audio_voice_panel,
                audio_next,
            ),
        ),
        setting_row(
            "settings-ui-show-vdo-debug",
            filter,
            "Show Screen Share & Stream debug panel",
            "Debug / advanced: show the read-only Screen Share & Stream VDO.ninja diagnostics panel in the workspace.",
            &[
                "debug",
                "advanced",
                "vdo",
                "screen",
                "share",
                "stream",
                "diagnostic",
                "panel",
            ],
            toggle_control(
                "settings-ui-show-vdo-debug-toggle",
                "Screen Share & Stream debug panel",
                draft.ui.show_vdo_debug_panel,
                vdo_next,
            ),
        ),
    ]
}
