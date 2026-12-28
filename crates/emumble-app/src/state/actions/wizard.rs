//! First-use setup wizard actions: navigation, drafting, captions, skip, and finish.

use emumble_core::{AppSettingsSnapshot, AudioDeviceDirectionDto, BackendCommand, NoticeLevel};

use super::super::models::SetupWizardStep;
use super::{AppState, UiAction};

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::OpenSetupWizard => open_wizard(state),
        UiAction::CloseSetupWizard => close_wizard(state),
        UiAction::SetupWizardNext => step_wizard(state, true),
        UiAction::SetupWizardBack => step_wizard(state, false),
        UiAction::SetupWizardSkip => skip_wizard(state),
        UiAction::SetupWizardFinish => finish_wizard(state),
        UiAction::UpdateSetupWizardDraft(snapshot) => update_draft(state, *snapshot),
        UiAction::ToggleSetupWizardAudioPicker(direction) => {
            state.setup_wizard.audio_picker =
                (state.setup_wizard.audio_picker != Some(direction)).then_some(direction);
            true
        }
        UiAction::SelectSetupWizardDevice {
            direction,
            device_id,
        } => select_device(state, direction, device_id),
        UiAction::ToggleSetupWizardPttCapture => {
            let active = !state.setup_wizard.ptt_capture_active;
            state.setup_wizard.ptt_capture_active = active;
            true
        }
        UiAction::CompleteSetupWizardPttCapture(shortcut) => {
            let value = (!shortcut.trim().is_empty()).then(|| shortcut.trim().to_owned());
            state.setup_wizard.ptt_capture_active = false;
            state.setup_wizard.draft.audio.ptt_shortcut = value;
            state.setup_wizard.save_error = None;
            true
        }
        _ => unreachable!("non-wizard action routed to actions::wizard"),
    }
}

fn open_wizard(state: &mut AppState) -> bool {
    if state.setup_wizard.open {
        return false;
    }
    state.setup_wizard = crate::state::SetupWizardState::opened_from(&state.settings);
    state.settings_panel.open = false;
    state.settings_panel.dirty = false;
    state.settings_panel.draft = state.settings.clone();
    state.settings_panel.search.clear();
    state.settings_panel.audio_picker = None;
    state.settings_panel.ptt_capture_active = false;
    state.color_scheme_editor = None;
    state.appearance_preview = None;
    state.identity_manager.open = false;
    state.bookmarks_open = false;
    state.queue_command(BackendCommand::RefreshAudioDevices);
    true
}

fn close_wizard(state: &mut AppState) -> bool {
    if !state.setup_wizard.open {
        return false;
    }
    state.setup_wizard.close();
    true
}

fn step_wizard(state: &mut AppState, forward: bool) -> bool {
    if !state.setup_wizard.open {
        return false;
    }
    let current = state.setup_wizard.step;
    let next = if forward {
        current.next()
    } else {
        current.previous()
    };
    let Some(next) = next else {
        return false;
    };
    state.setup_wizard.step = next;
    state.setup_wizard.audio_picker =
        (next == SetupWizardStep::Devices).then_some(AudioDeviceDirectionDto::Input);
    state.setup_wizard.ptt_capture_active = false;
    state.setup_wizard.save_error = None;
    if next == SetupWizardStep::Devices {
        state.queue_command(BackendCommand::RefreshAudioDevices);
    }
    true
}

fn update_draft(state: &mut AppState, snapshot: AppSettingsSnapshot) -> bool {
    if state.setup_wizard.draft == snapshot {
        return false;
    }
    state.setup_wizard.draft = snapshot;
    state.setup_wizard.save_error = None;
    true
}

fn select_device(
    state: &mut AppState,
    direction: AudioDeviceDirectionDto,
    device_id: Option<String>,
) -> bool {
    match direction {
        AudioDeviceDirectionDto::Input => {
            state.setup_wizard.draft.audio.input_device_id = device_id;
        }
        AudioDeviceDirectionDto::Output => {
            state.setup_wizard.draft.audio.output_device_id = device_id;
        }
    }
    state.setup_wizard.audio_picker = match direction {
        AudioDeviceDirectionDto::Input => Some(AudioDeviceDirectionDto::Output),
        AudioDeviceDirectionDto::Output => None,
    };
    state.setup_wizard.save_error = None;
    true
}

fn skip_wizard(state: &mut AppState) -> bool {
    if !state.setup_wizard.open {
        return false;
    }
    let mut snapshot = state.settings.clone();
    snapshot.ui.setup_wizard_completed = true;
    apply_and_close(state, snapshot);
    state.push_notification(
        NoticeLevel::Info,
        "Setup wizard skipped. You can reopen it from Settings > Interface.".to_owned(),
    );
    true
}

fn finish_wizard(state: &mut AppState) -> bool {
    if !state.setup_wizard.open {
        return false;
    }
    let mut snapshot = state.setup_wizard.draft.clone();
    snapshot.ui.setup_wizard_completed = true;
    if let Err(err) = snapshot.validate() {
        state.setup_wizard.save_error = Some(err.to_string());
        return true;
    }
    apply_and_close(state, snapshot);
    state.push_notification(
        NoticeLevel::Info,
        "Setup complete. Your audio settings are saved.".to_owned(),
    );
    true
}

fn apply_and_close(state: &mut AppState, snapshot: AppSettingsSnapshot) {
    state.settings = snapshot.clone();
    if !state.settings_panel.dirty {
        state.settings_panel.draft = snapshot.clone();
    }
    state.setup_wizard.close();
    state.queue_command(BackendCommand::ApplySettings(snapshot));
}
