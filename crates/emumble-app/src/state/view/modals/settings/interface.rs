//! Interface theme, density, shortcuts, and tray sections for the Settings popup.

use emumble_core::AppSettingsSnapshot;
use emumble_core::config::UiDensity;
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::super::super::theme;
use super::super::super::super::{AppState, UiAction};
use super::controls::{
    Filter, secondary_button, section, setting_row, space, toggle_control, update_choice,
};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    let mut out = Vec::new();
    if let Some(appearance) = section(
        "settings-appearance-section",
        "Appearance",
        appearance_rows(s, &draft, filter),
    ) {
        out.push(appearance);
    }
    if let Some(editor) = super::theme_editor::section(s, filter) {
        out.push(editor);
    }
    if let Some(shortcuts) = section(
        "settings-shortcuts-section",
        "Keyboard Shortcuts",
        shortcut_rows(&draft, filter),
    ) {
        out.push(shortcuts);
    }
    if let Some(tray) = section(
        "settings-tray-section",
        "Window & Tray",
        tray_rows(&draft, filter),
    ) {
        out.push(tray);
    }
    if let Some(certificates) = section(
        "settings-certificates-section",
        "Certificates",
        certificate_rows(&draft, filter),
    ) {
        out.push(certificates);
    }
    if let Some(advanced) = section(
        "settings-advanced-section",
        "Debug / Advanced",
        advanced_rows(&draft, filter),
    ) {
        out.push(advanced);
    }
    if let Some(notifications) = super::notifications::render_section(s, filter) {
        out.push(notifications);
    }
    out
}

fn appearance_rows(s: &AppState, draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let themes = super::themes::picker(s, draft);
    let mut densities = row()
        .key("settings-density-options")
        .gap(space(tok::space::S1));
    for (density, label, key) in [
        (UiDensity::Compact, "Compact", "compact"),
        (UiDensity::Standard, "Standard", "standard"),
    ] {
        let mut next = draft.clone();
        next.ui.density = density;
        densities = densities.child(update_choice(
            &format!("settings-density-{key}"),
            label,
            draft.ui.density == density,
            next,
        ));
    }
    let current = draft
        .ui
        .custom_theme
        .as_deref()
        .and_then(|id| s.custom_themes.iter().find(|theme| theme.id == id))
        .map(|theme| format!("{} (custom)", theme.name))
        .unwrap_or_else(|| format!("{:?}", draft.ui.theme));
    vec![
        setting_row(
            "settings-ui-theme",
            filter,
            "Theme",
            &format!(
                "Current: {current}. Hover a theme to preview it live; save to apply. Custom themes are stored as JSON."
            ),
            &[
                "theme",
                "themes",
                "appearance",
                "dark",
                "light",
                "system",
                "color",
                "custom",
                "json",
                "hover",
                "preview",
            ],
            themes,
        ),
        setting_row(
            "settings-ui-density",
            filter,
            "Layout density",
            &format!(
                "Current: {:?}. Compact reduces padding and gaps throughout the shell.",
                draft.ui.density
            ),
            &["density", "spacing", "compact", "layout", "appearance"],
            densities,
        ),
    ]
}

fn shortcut_rows(draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let t = theme::current_theme();
    let mut mute_next = draft.clone();
    mute_next.ui.mute_shortcut = Some("Ctrl+M".to_owned());
    let mut deafen_next = draft.clone();
    deafen_next.ui.deafen_shortcut = Some("Ctrl+D".to_owned());
    let mut clear_mute = draft.clone();
    clear_mute.ui.mute_shortcut = None;
    let mut clear_deafen = draft.clone();
    clear_deafen.ui.deafen_shortcut = None;
    vec![
        setting_row(
            "settings-ui-mute-shortcut",
            filter,
            "Mute shortcut",
            &format!(
                "Current: {}",
                draft.ui.mute_shortcut.as_deref().unwrap_or("unbound")
            ),
            &["shortcut", "hotkey", "mute", "keyboard"],
            row()
                .gap(space(tok::space::S1))
                .items_center()
                .child(
                    text(draft.ui.mute_shortcut.as_deref().unwrap_or("unbound"))
                        .key("settings-ui-mute-shortcut-value")
                        .font(type_::MONO_CAPTION.mono())
                        .color(t.text_secondary),
                )
                .child(update_choice(
                    "settings-ui-mute-shortcut-bind",
                    "Bind Ctrl+M",
                    draft.ui.mute_shortcut.as_deref() == Some("Ctrl+M"),
                    mute_next,
                ))
                .child(secondary_button(
                    "settings-ui-mute-shortcut-clear",
                    "Clear",
                    super::super::super::super::UiAction::UpdateSettingsDraft(Box::new(clear_mute)),
                )),
        ),
        setting_row(
            "settings-ui-deafen-shortcut",
            filter,
            "Deafen shortcut",
            &format!(
                "Current: {}",
                draft.ui.deafen_shortcut.as_deref().unwrap_or("unbound")
            ),
            &["shortcut", "hotkey", "deafen", "keyboard"],
            row()
                .gap(space(tok::space::S1))
                .items_center()
                .child(
                    text(draft.ui.deafen_shortcut.as_deref().unwrap_or("unbound"))
                        .key("settings-ui-deafen-shortcut-value")
                        .font(type_::MONO_CAPTION.mono())
                        .color(t.text_secondary),
                )
                .child(update_choice(
                    "settings-ui-deafen-shortcut-bind",
                    "Bind Ctrl+D",
                    draft.ui.deafen_shortcut.as_deref() == Some("Ctrl+D"),
                    deafen_next,
                ))
                .child(secondary_button(
                    "settings-ui-deafen-shortcut-clear",
                    "Clear",
                    super::super::super::super::UiAction::UpdateSettingsDraft(Box::new(
                        clear_deafen,
                    )),
                )),
        ),
    ]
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

fn tray_rows(draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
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

fn advanced_rows(draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let mut summary_next = draft.clone();
    summary_next.ui.show_mumble_session_summary = !draft.ui.show_mumble_session_summary;
    let mut audio_next = draft.clone();
    audio_next.ui.show_audio_voice_panel = !draft.ui.show_audio_voice_panel;
    vec![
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
    ]
}
