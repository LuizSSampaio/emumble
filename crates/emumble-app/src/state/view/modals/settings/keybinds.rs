//! Keyboard shortcut bindings for call controls.

use emumble_core::AppSettingsSnapshot;
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::super::super::theme;
use super::super::super::super::{AppState, SettingsTab, UiAction};
use super::controls::{
    Filter, choice_button_enabled, secondary_button, secondary_button_enabled, section,
    setting_row, space,
};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    let mut out = Vec::new();
    if let Some(shortcuts) = section(
        "settings-shortcuts-section",
        "Call Shortcuts",
        shortcut_rows(&draft, filter),
    ) {
        out.push(shortcuts);
    }
    if let Some(ptt) = section(
        "settings-keybinds-ptt-section",
        "Push-to-Talk",
        ptt_link_rows(&draft, filter),
    ) {
        out.push(ptt);
    }
    out
}

fn ptt_link_rows(draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let current = draft.audio.ptt_shortcut.as_deref().unwrap_or("unbound");
    vec![setting_row(
        "settings-keybinds-ptt-link",
        filter,
        "Push-to-talk key",
        &format!(
            "Current: {current}. The PTT hotkey and release delay are configured next to the transmission mode."
        ),
        &[
            "ptt",
            "push to talk",
            "hotkey",
            "keybind",
            "shortcut",
            "key",
        ],
        secondary_button(
            "settings-open-voice-audio",
            "Open Voice & Audio",
            UiAction::SelectSettingsTab(SettingsTab::VoiceAudio),
        ),
    )]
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
            &["shortcut", "hotkey", "mute", "keyboard", "keybind"],
            row()
                .gap(space(tok::space::S1))
                .items_center()
                .child(
                    text(draft.ui.mute_shortcut.as_deref().unwrap_or("unbound"))
                        .key("settings-ui-mute-shortcut-value")
                        .font(type_::MONO_CAPTION.mono())
                        .color(t.text_secondary),
                )
                .child({
                    let bound = draft.ui.mute_shortcut.as_deref() == Some("Ctrl+M");
                    choice_button_enabled(
                        "settings-ui-mute-shortcut-bind",
                        "Bind Ctrl+M",
                        bound,
                        UiAction::UpdateSettingsDraft(Box::new(mute_next)),
                        !bound,
                    )
                })
                .child(secondary_button_enabled(
                    "settings-ui-mute-shortcut-clear",
                    "Clear",
                    UiAction::UpdateSettingsDraft(Box::new(clear_mute)),
                    draft.ui.mute_shortcut.is_some(),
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
            &["shortcut", "hotkey", "deafen", "keyboard", "keybind"],
            row()
                .gap(space(tok::space::S1))
                .items_center()
                .child(
                    text(draft.ui.deafen_shortcut.as_deref().unwrap_or("unbound"))
                        .key("settings-ui-deafen-shortcut-value")
                        .font(type_::MONO_CAPTION.mono())
                        .color(t.text_secondary),
                )
                .child({
                    let bound = draft.ui.deafen_shortcut.as_deref() == Some("Ctrl+D");
                    choice_button_enabled(
                        "settings-ui-deafen-shortcut-bind",
                        "Bind Ctrl+D",
                        bound,
                        UiAction::UpdateSettingsDraft(Box::new(deafen_next)),
                        !bound,
                    )
                })
                .child(secondary_button_enabled(
                    "settings-ui-deafen-shortcut-clear",
                    "Clear",
                    UiAction::UpdateSettingsDraft(Box::new(clear_deafen)),
                    draft.ui.deafen_shortcut.is_some(),
                )),
        ),
    ]
}
