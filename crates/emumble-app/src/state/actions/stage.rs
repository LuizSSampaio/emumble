//! Video stage layout, stream controls, and screen share picker UI actions.

use emumble_core::BackendCommand;
use emumble_core::events::{VdoChannelSwitchPolicy, VdoPublishStartDto};

use super::super::models::UiEffect;
use super::{AppState, UiAction};

const MAX_STREAM_GAIN_MILLIS: u16 = 2_000;

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::SetStageLayout(layout) => {
            if state.stage.layout == layout {
                return false;
            }
            state.stage.layout = layout;
            let fullscreen = layout == super::super::models::StageLayout::Fullscreen;
            state.queue_effect(UiEffect::SetFullscreen(fullscreen));
            true
        }
        UiAction::FocusStream(stream_id) => {
            state.stage.focused_stream = Some(stream_id);
            state.stage.layout = super::super::models::StageLayout::Focus;
            true
        }
        UiAction::ClearFocusedStream => {
            let had = state.stage.focused_stream.take().is_some();
            if state.stage.layout == super::super::models::StageLayout::Focus {
                state.stage.layout = super::super::models::StageLayout::Grid;
            }
            had
        }
        UiAction::ToggleStreamStats(stream_id) => {
            let control = state.stage.control_mut(&stream_id);
            control.stats_overlay = !control.stats_overlay;
            true
        }
        UiAction::SetStreamGain {
            stream_id,
            gain_millis,
        } => {
            let gain = gain_millis.min(MAX_STREAM_GAIN_MILLIS);
            let control = state.stage.control_mut(&stream_id);
            if control.gain_millis == gain {
                return false;
            }
            control.gain_millis = gain;
            state.queue_command(BackendCommand::SetVdoStreamGainMillis {
                stream_id,
                gain_millis: gain,
            });
            true
        }
        UiAction::SetStreamMuted { stream_id, muted } => {
            let control = state.stage.control_mut(&stream_id);
            if control.muted == muted {
                return false;
            }
            control.muted = muted;
            state.queue_command(BackendCommand::SetVdoStreamMuted { stream_id, muted });
            true
        }
        UiAction::ToggleStageFullscreen => {
            let next = state.stage.layout != super::super::models::StageLayout::Fullscreen;
            state.stage.layout = if next {
                super::super::models::StageLayout::Fullscreen
            } else {
                super::super::models::StageLayout::Grid
            };
            state.queue_effect(UiEffect::SetFullscreen(next));
            true
        }
        UiAction::OpenSharePicker => {
            state.share_picker.open = true;
            state.share_picker.loading = true;
            state.share_picker.error = None;
            state.share_picker.preset = state.settings.vdo.default_preset.clone();
            state.share_picker.encoder = state.settings.vdo.preferred_encoder;
            state.share_picker.include_system_audio = state.settings.vdo.include_system_audio;
            state.share_picker.sync_from_fields();
            state.queue_command(BackendCommand::RefreshCaptureSources);
            true
        }
        UiAction::CloseSharePicker => {
            let had = state.share_picker.open;
            state.share_picker.open = false;
            had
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
        UiAction::StopSharing => {
            state.stage.share_audio_muted = false;
            state.queue_command(BackendCommand::StopScreenShare);
            true
        }
        UiAction::ToggleShareAudioMute => {
            let Some(stream_id) = state
                .vdo_streams
                .values()
                .find(|stream| {
                    stream.role == emumble_core::VdoRoleDto::Publish
                        && stream.state != emumble_core::VdoStreamStateDto::Stopped
                })
                .map(|stream| stream.stream_id.clone())
            else {
                return false;
            };
            let muted = !state.stage.share_audio_muted;
            state.stage.share_audio_muted = muted;
            state.queue_command(BackendCommand::SetVdoStreamMuted { stream_id, muted });
            true
        }
        _ => unreachable!("non-stage action routed to actions::stage"),
    }
}

fn start_sharing(state: &mut AppState) -> bool {
    state.share_picker.collect_fields();
    let Some(source_id) = state.share_picker.selected_source.clone() else {
        state.share_picker.error = Some("Select a screen or window to share.".to_owned());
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
    state.queue_command(BackendCommand::StartScreenShare(dto));
    true
}
