//! Screen share picker and start-flow UI action handlers.

use emumble_core::events::{VdoChannelSwitchPolicy, VdoPublishStartDto};
use emumble_core::{BackendCommand, NoticeLevel};

use super::super::{AppState, UiAction};

const WAYLAND_PORTAL_SOURCE_ID: &str = "wayland-portal";

pub(super) fn dispatch_share(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::BeginScreenShare => begin_screen_share(state),
        UiAction::OpenSharePicker => open_share_picker(state),
        UiAction::CloseSharePicker => {
            let had = state.share_picker.open;
            state.share_picker.open = false;
            had
        }
        UiAction::ToggleSharePickerAdvanced => {
            state.share_picker.show_advanced = !state.share_picker.show_advanced;
            true
        }
        UiAction::RefreshCaptureSources => {
            state.share_picker.loading = true;
            state.share_picker.error = None;
            state.queue_command(BackendCommand::RefreshCaptureSources);
            true
        }
        UiAction::CaptureSourcesLoaded(sources) => state.apply_capture_sources(sources),
        UiAction::SelectShareSource(source_id) => {
            if state.share_picker.selected_source.as_deref() == Some(source_id.as_str()) {
                return false;
            }
            state.share_picker.selected_source = Some(source_id);
            true
        }
        UiAction::ToggleShareSystemAudio => {
            state.share_picker.include_system_audio = !state.share_picker.include_system_audio;
            true
        }
        UiAction::SetSharePreset(preset) => {
            if state.share_picker.preset == preset {
                return false;
            }
            state.share_picker.preset = preset;
            true
        }
        UiAction::SetShareEncoder(encoder) => {
            if state.share_picker.encoder == encoder {
                return false;
            }
            state.share_picker.encoder = encoder;
            true
        }
        UiAction::SetSharePassword(password) => {
            if state.share_picker.password == password {
                return false;
            }
            state.share_picker.password = password;
            state.share_picker.sync_from_fields();
            true
        }
        UiAction::StartSharing => start_sharing(state),
        _ => unreachable!("non-stage action routed to actions::stage::share"),
    }
}

fn begin_screen_share(state: &mut AppState) -> bool {
    if state.has_active_local_share() {
        return false;
    }
    if state.share_picker.has_native_display_selector
        && !state.settings.ui.show_advanced_screen_share
    {
        let Some(channel_id) = state.current_channel_id() else {
            state.push_notification(
                NoticeLevel::Warning,
                "Join a channel before starting screen share.".to_owned(),
            );
            return true;
        };
        let source_id = state
            .capture_sources
            .first()
            .map(|src| src.id.clone())
            .unwrap_or_else(|| WAYLAND_PORTAL_SOURCE_ID.to_owned());
        let dto = VdoPublishStartDto {
            source_id,
            label: "Screen Share".to_owned(),
            channel_id: Some(channel_id),
            preset: state.settings.vdo.default_preset.clone(),
            encoder: state.settings.vdo.preferred_encoder,
            codec: None,
            include_system_audio: state.settings.vdo.include_system_audio,
            password: None,
            no_password: true,
            include_password_in_invite: false,
            channel_switch_policy: VdoChannelSwitchPolicy::default(),
        };
        if let Err(err) = dto.validate() {
            state.push_notification(NoticeLevel::Error, err.to_string());
            return true;
        }
        state.stage.share_audio_muted = false;
        state.stage.local_preview_paused = false;
        let paused = state.is_local_preview_effectively_paused();
        state.queue_command(BackendCommand::SetLocalSharePreviewPaused(paused));
        state.queue_command(BackendCommand::StartScreenShare(dto));
        return true;
    }
    open_share_picker(state)
}

fn open_share_picker(state: &mut AppState) -> bool {
    state.share_picker.open = true;
    state.share_picker.error = None;
    state.share_picker.preset = state.settings.vdo.default_preset.clone();
    state.share_picker.encoder = state.settings.vdo.preferred_encoder;
    state.share_picker.include_system_audio = state.settings.vdo.include_system_audio;
    state.share_picker.show_advanced = state.settings.ui.show_advanced_screen_share;
    state.share_picker.loading = !state.share_picker.has_native_display_selector;
    if state.share_picker.has_native_display_selector
        && state.share_picker.selected_source.is_none()
    {
        state.share_picker.selected_source = Some(WAYLAND_PORTAL_SOURCE_ID.to_owned());
    }
    state.share_picker.sync_from_fields();
    state.queue_command(BackendCommand::RefreshCaptureSources);
    true
}

fn start_sharing(state: &mut AppState) -> bool {
    state.share_picker.collect_fields();
    let Some(source_id) = state.share_picker.selected_source.clone().or_else(|| {
        state
            .share_picker
            .has_native_display_selector
            .then(|| WAYLAND_PORTAL_SOURCE_ID.to_owned())
    }) else {
        state.share_picker.open = true;
        state.share_picker.error = Some("Select a display or window to share.".to_owned());
        return false;
    };
    let password =
        (!state.share_picker.password.is_empty()).then(|| state.share_picker.password.clone());
    let label = if state.share_picker.label.trim().is_empty() {
        "Screen Share".to_owned()
    } else {
        state.share_picker.label.trim().to_owned()
    };
    let dto = VdoPublishStartDto {
        source_id,
        label,
        channel_id: state.current_channel_id(),
        preset: state.share_picker.preset.clone(),
        encoder: state.share_picker.encoder,
        codec: None,
        include_system_audio: state.share_picker.include_system_audio,
        no_password: password.is_none(),
        password,
        include_password_in_invite: false,
        channel_switch_policy: VdoChannelSwitchPolicy::default(),
    };
    if let Err(err) = dto.validate() {
        state.share_picker.error = Some(err.to_string());
        return false;
    }
    state.share_picker.error = None;
    state.share_picker.open = false;
    state.share_picker.password.clear();
    state.share_picker.sync_from_fields();
    state.stage.share_audio_muted = false;
    state.stage.local_preview_paused = false;
    let paused = state.is_local_preview_effectively_paused();
    state.queue_command(BackendCommand::SetLocalSharePreviewPaused(paused));
    state.queue_command(BackendCommand::StartScreenShare(dto));
    true
}
