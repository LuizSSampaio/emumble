//! Settings panel, audio transmission controls, and window/tray UI actions.

use emumble_core::{BackendCommand, NoticeLevel, UpdatePhaseDto, UpdateStatusDto};

use super::super::models::UiEffect;
use super::{AppState, UiAction};

mod color_schemes;

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::OpenSettings => open_settings(state),
        UiAction::OpenSettingsTab(tab) => {
            let opened = open_settings(state);
            let search_cleared = !state.settings_panel.search.is_empty();
            state.settings_panel.search.clear();
            state.settings_panel.audio_picker = None;
            let tab_changed = state.settings_panel.tab != tab;
            state.settings_panel.tab = tab;
            opened || search_cleared || tab_changed
        }
        UiAction::CloseSettings => {
            let had = state.settings_panel.open
                || state.settings_panel.ptt_capture_active
                || state.settings_panel.dirty
                || state.color_scheme_editor.is_some();
            state.settings_panel.open = false;
            state.settings_panel.ptt_capture_active = false;
            state.settings_panel.dirty = false;
            state.settings_panel.search.clear();
            state.settings_panel.audio_picker = None;
            state.settings_panel.draft = state.settings.clone();
            state.color_scheme_editor = None;
            state.appearance_preview = None;
            had
        }
        UiAction::SelectSettingsTab(tab) => {
            let had_search = !state.settings_panel.search.is_empty();
            state.settings_panel.search.clear();
            state.settings_panel.audio_picker = None;
            if state.settings_panel.tab == tab {
                return had_search;
            }
            state.settings_panel.tab = tab;
            true
        }
        UiAction::SelectColorScheme(scheme_id) => {
            let changed = state.settings_panel.draft.ui.color_scheme != scheme_id;
            state.settings_panel.draft.ui.color_scheme = scheme_id;
            state.settings_panel.dirty = state.settings_panel.draft != state.settings;
            state.settings_panel.save_error = None;
            changed
        }
        UiAction::ClearSettingsSearch => {
            let had = !state.settings_panel.search.is_empty();
            state.settings_panel.search.clear();
            had
        }
        UiAction::UpdateSettingsDraft(snapshot) => {
            let snapshot = *snapshot;
            let dirty = snapshot != state.settings;
            let changed =
                state.settings_panel.draft != snapshot || state.settings_panel.dirty != dirty;
            state.settings_panel.draft = snapshot;
            state.settings_panel.dirty = dirty;
            state.settings_panel.audio_picker = None;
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
            state.settings_panel.audio_picker = None;
            state.settings_panel.save_error = None;
            had
        }
        action @ (UiAction::PreviewAppearance(_)
        | UiAction::ClearAppearancePreview(_)
        | UiAction::OpenNewColorSchemeEditor
        | UiAction::OpenColorSchemeEditor(_)
        | UiAction::CloseColorSchemeEditor
        | UiAction::SetColorSchemeEditorVariant(_)
        | UiAction::ColorSchemeEditorCopyOtherVariant
        | UiAction::ColorSchemeEditorResetVariant
        | UiAction::ColorSchemeEditorApplyPreset(_)
        | UiAction::SaveColorScheme
        | UiAction::DeleteColorScheme(_)) => color_schemes::dispatch(state, action),
        UiAction::CheckForUpdates => {
            state.update_status = UpdateStatusDto::checking();
            state.queue_command(BackendCommand::CheckForUpdates {
                auto_install: false,
            });
            true
        }
        UiAction::InstallUpdate => {
            if state.update_status.phase != UpdatePhaseDto::Available {
                return false;
            }
            state.update_status.phase = UpdatePhaseDto::Downloading;
            state.update_status.message = Some(format!(
                "Downloading emumble {}...",
                state
                    .update_status
                    .latest_version
                    .as_deref()
                    .unwrap_or("update")
            ));
            state.queue_command(BackendCommand::InstallUpdate);
            true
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
        UiAction::ToggleAudioDevicePicker(direction) => {
            state.settings_panel.audio_picker =
                (state.settings_panel.audio_picker != Some(direction)).then_some(direction);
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
            state.self_muted = deaf;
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
            let prev = state.is_local_preview_effectively_paused();
            state.stage.window_activity.visible = true;
            let next = state.is_local_preview_effectively_paused();
            if prev != next {
                state.queue_command(BackendCommand::SetLocalSharePreviewPaused(next));
            }
            state.queue_effect(UiEffect::ShowWindow);
            true
        }
        UiAction::HideWindow => {
            let prev = state.is_local_preview_effectively_paused();
            state.stage.window_activity.visible = false;
            let next = state.is_local_preview_effectively_paused();
            if prev != next {
                state.queue_command(BackendCommand::SetLocalSharePreviewPaused(next));
            }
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

fn open_settings(state: &mut AppState) -> bool {
    if state.settings_panel.open {
        return false;
    }
    if !state.settings_panel.dirty {
        state.settings_panel.draft = state.settings.clone();
    }
    state.identity_manager.open = false;
    state.settings_panel.open = true;
    state.settings_panel.search.clear();
    state.settings_panel.audio_picker = None;
    state.settings_panel.save_error = None;
    state.color_scheme_editor = None;
    state.appearance_preview = None;
    state.queue_command(BackendCommand::RefreshAudioDevices);
    true
}

fn save_settings(state: &mut AppState) -> bool {
    let snapshot = state.settings_panel.draft.clone();
    if let Err(err) = snapshot.validate() {
        state.settings_panel.save_error = Some(err.to_string());
        return false;
    }
    let prev_paused = state.is_local_preview_effectively_paused();
    let auto_update_enabled = snapshot.ui.auto_update && !state.settings.ui.auto_update;
    state.settings = snapshot.clone();
    state.settings_panel.dirty = false;
    state.settings_panel.audio_picker = None;
    state.settings_panel.save_error = None;
    state.queue_command(BackendCommand::ApplySettings(snapshot));
    let next_paused = state.is_local_preview_effectively_paused();
    if prev_paused != next_paused {
        state.queue_command(BackendCommand::SetLocalSharePreviewPaused(next_paused));
    }
    if auto_update_enabled {
        state.update_status = UpdateStatusDto::checking();
        state.queue_command(BackendCommand::CheckForUpdates { auto_install: true });
    }
    state.push_notification(NoticeLevel::Info, "Settings saved.".to_owned());
    true
}
