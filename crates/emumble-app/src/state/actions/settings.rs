//! Settings panel, audio transmission controls, and window/tray UI actions.

use emumble_core::{BackendCommand, NoticeLevel};

use super::super::models::UiEffect;
use super::{AppState, UiAction};

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::OpenSettings => {
            if state.settings_panel.open {
                return false;
            }
            if !state.settings_panel.dirty {
                state.settings_panel.draft = state.settings.clone();
            }
            state.identity_manager.open = false;
            state.settings_panel.open = true;
            state.settings_panel.search.clear();
            state.settings_panel.save_error = None;
            state.queue_command(BackendCommand::RefreshAudioDevices);
            true
        }
        UiAction::CloseSettings => {
            let had = state.settings_panel.open
                || state.settings_panel.ptt_capture_active
                || state.settings_panel.dirty;
            state.settings_panel.open = false;
            state.settings_panel.ptt_capture_active = false;
            state.settings_panel.dirty = false;
            state.settings_panel.search.clear();
            state.settings_panel.draft = state.settings.clone();
            had
        }
        UiAction::SelectSettingsTab(tab) => {
            let had_search = !state.settings_panel.search.is_empty();
            state.settings_panel.search.clear();
            if state.settings_panel.tab == tab {
                return had_search;
            }
            state.settings_panel.tab = tab;
            true
        }
        UiAction::ClearSettingsSearch => {
            let had = !state.settings_panel.search.is_empty();
            state.settings_panel.search.clear();
            had
        }
        UiAction::UpdateSettingsDraft(snapshot) => {
            let dirty = snapshot != state.settings;
            let changed =
                state.settings_panel.draft != snapshot || state.settings_panel.dirty != dirty;
            state.settings_panel.draft = snapshot;
            state.settings_panel.dirty = dirty;
            state.settings_panel.save_error = None;
            changed
        }
        UiAction::SaveSettings => save_settings(state),
        UiAction::ResetSettingsDraft => {
            let had = state.settings_panel.dirty
                || state.settings_panel.draft != state.settings
                || state.settings_panel.save_error.is_some();
            state.settings_panel.draft = state.settings.clone();
            state.settings_panel.dirty = false;
            state.settings_panel.save_error = None;
            had
        }
        UiAction::TogglePttCapture => {
            let active = !state.settings_panel.ptt_capture_active;
            state.settings_panel.ptt_capture_active = active;
            if active {
                state.settings_panel.ptt_capture_value = None;
            }
            true
        }
        UiAction::CompletePttCapture(shortcut) => {
            let value = (!shortcut.trim().is_empty()).then(|| shortcut.trim().to_owned());
            state.settings_panel.ptt_capture_active = false;
            state.settings_panel.ptt_capture_value = value.clone();
            let changed = state.settings_panel.draft.audio.ptt_shortcut != value;
            state.settings_panel.draft.audio.ptt_shortcut = value;
            if changed {
                state.settings_panel.dirty = true;
            }
            state.settings_panel.save_error = None;
            true
        }
        UiAction::StartAudioPreview => {
            state.queue_command(BackendCommand::StartAudioPreview);
            true
        }
        UiAction::StopAudioPreview => {
            state.queue_command(BackendCommand::StopAudioPreview);
            true
        }
        UiAction::RefreshAudioDevices => {
            state.queue_command(BackendCommand::RefreshAudioDevices);
            true
        }
        UiAction::SetSelfMute(muted) => {
            if state.self_muted == muted {
                return false;
            }
            state.self_muted = muted;
            state.queue_command(BackendCommand::SetSelfMute(muted));
            true
        }
        UiAction::SetSelfDeaf(deaf) => {
            if state.self_deafened == deaf {
                return false;
            }
            state.self_deafened = deaf;
            state.queue_command(BackendCommand::SetSelfDeaf(deaf));
            true
        }
        UiAction::ToggleSelfMute => {
            let next = !state.self_muted;
            dispatch(state, UiAction::SetSelfMute(next))
        }
        UiAction::ToggleSelfDeaf => {
            let next = !state.self_deafened;
            dispatch(state, UiAction::SetSelfDeaf(next))
        }
        UiAction::Disconnect => {
            state.queue_command(BackendCommand::Disconnect);
            state.bookmarks_open = false;
            state.settings_panel.open = false;
            true
        }
        UiAction::ShowWindow => {
            state.queue_effect(UiEffect::ShowWindow);
            true
        }
        UiAction::HideWindow => {
            state.queue_effect(UiEffect::HideWindow);
            true
        }
        UiAction::Quit => {
            state.queue_effect(UiEffect::Quit);
            true
        }
        _ => unreachable!("non-settings action routed to actions::settings"),
    }
}

fn save_settings(state: &mut AppState) -> bool {
    let snapshot = state.settings_panel.draft.clone();
    if let Err(err) = snapshot.validate() {
        state.settings_panel.save_error = Some(err.to_string());
        return false;
    }
    state.settings = snapshot.clone();
    state.settings_panel.dirty = false;
    state.settings_panel.save_error = None;
    state.queue_command(BackendCommand::ApplySettings(snapshot));
    state.push_notification(NoticeLevel::Info, "Settings saved.".to_owned());
    true
}
