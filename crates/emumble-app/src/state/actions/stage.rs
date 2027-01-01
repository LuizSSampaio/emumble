//! Video stage layout, stream controls, and screen share picker UI actions.

mod share;

use emumble_core::BackendCommand;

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
        UiAction::ToggleLocalPreviewPaused => {
            let next = !state.stage.local_preview_paused;
            set_local_preview_paused(state, next)
        }
        UiAction::SetLocalPreviewPaused(paused) => set_local_preview_paused(state, paused),
        UiAction::SetWindowFocused(focused) => {
            if state.stage.window_activity.focused == focused {
                return false;
            }
            let prev = state.is_local_preview_effectively_paused();
            state.stage.window_activity.focused = focused;
            sync_preview_pause_command(state, prev)
        }
        UiAction::SetWindowVisible(visible) => {
            if state.stage.window_activity.visible == visible {
                return false;
            }
            let prev = state.is_local_preview_effectively_paused();
            state.stage.window_activity.visible = visible;
            sync_preview_pause_command(state, prev)
        }
        UiAction::StopSharing => {
            state.stage.share_audio_muted = false;
            state.stage.local_preview_paused = false;
            state.queue_command(BackendCommand::SetLocalSharePreviewPaused(false));
            state.queue_command(BackendCommand::StopScreenShare);
            true
        }
        UiAction::ToggleShareAudioMute => {
            let Some(stream_id) = state.active_local_share_id().map(str::to_owned) else {
                return false;
            };
            let muted = !state.stage.share_audio_muted;
            state.stage.share_audio_muted = muted;
            state.queue_command(BackendCommand::SetVdoStreamMuted { stream_id, muted });
            true
        }
        other => share::dispatch_share(state, other),
    }
}

fn set_local_preview_paused(state: &mut AppState, paused: bool) -> bool {
    if state.stage.local_preview_paused == paused {
        return false;
    }
    state.stage.local_preview_paused = paused;
    let effective = state.is_local_preview_effectively_paused();
    state.queue_command(BackendCommand::SetLocalSharePreviewPaused(effective));
    true
}

fn sync_preview_pause_command(state: &mut AppState, prev_effective: bool) -> bool {
    let next = state.is_local_preview_effectively_paused();
    if prev_effective != next {
        state.queue_command(BackendCommand::SetLocalSharePreviewPaused(next));
        true
    } else {
        false
    }
}
