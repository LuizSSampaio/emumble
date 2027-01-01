//! Connection phase transition and disconnect session reset helpers.

use emumble_core::{ConnectionPhase, VdoSignalingStateDto};

use super::{super::ChatTab, AppState};

pub(super) fn apply_connection_phase(state: &mut AppState, phase: ConnectionPhase) -> bool {
    let phase_changed = state.connection_phase != phase;
    state.connection_phase = phase;

    let cleared_tofu = if phase != ConnectionPhase::TofuPromptRequired {
        let had_tofu = state.pending_tofu.take().is_some();
        let had_san = !state.pending_tofu_san.is_empty();
        state.pending_tofu_san.clear();
        had_tofu || had_san
    } else {
        false
    };

    let cleared_session = if phase == ConnectionPhase::Disconnected {
        clear_live_session_fields(state)
    } else {
        false
    };

    phase_changed || cleared_tofu || cleared_session
}

pub(super) fn clear_live_session_fields(state: &mut AppState) -> bool {
    let had_any = state.server_snapshot.is_some()
        || !state.channels.is_empty()
        || !state.users.is_empty()
        || !state.permissions.is_empty()
        || !state.chat_messages.is_empty()
        || !state.user_stats.is_empty()
        || !state.registered_users.is_empty()
        || !state.ban_list.is_empty()
        || state.voice_transport.is_some()
        || !state.speaking_sessions.is_empty()
        || state.voice_metrics.is_some()
        || state.vdo_signaling_state != VdoSignalingStateDto::Disconnected
        || !state.vdo_channel_streams.is_empty()
        || !state.vdo_streams.is_empty()
        || !state.vdo_metrics.is_empty()
        || !state.vdo_frames.is_empty()
        || state.vdo_password_prompt_stream.is_some()
        || state.channel_tree.active_channel.is_some()
        || state.channel_tree.selected_channel.is_some()
        || state.chat.active_tab != ChatTab::Channel(0)
        || state.chat.image_viewer.is_some();

    state.server_snapshot = None;
    state.channels.clear();
    state.users.clear();
    state.permissions.clear();
    state.chat_messages.clear();
    state.user_stats.clear();
    state.registered_users.clear();
    state.ban_list.clear();
    state.voice_transport = None;
    state.speaking_sessions.clear();
    state.voice_metrics = None;
    state.vdo_signaling_state = VdoSignalingStateDto::Disconnected;
    state.vdo_channel_streams.clear();
    state.vdo_streams.clear();
    state.vdo_metrics.clear();
    state.vdo_frames.clear();
    state.vdo_password_prompt_stream = None;
    state.channel_tree.active_channel = None;
    state.channel_tree.selected_channel = None;
    state.chat.active_tab = ChatTab::Channel(0);
    state.chat.unread.clear();
    state.chat.watched_streams.clear();
    state.chat.watch_generations.clear();
    state.chat.password_drafts.clear();
    state.chat.password_edits.clear();
    state.chat.emoji_picker_open = false;
    state.chat.image_viewer = None;
    state.stage.controls.clear();
    state.stage.focused_stream = None;
    state.stage.layout = crate::state::StageLayout::Grid;
    state.stage.share_audio_muted = false;
    state.stage.local_preview_paused = false;
    state.share_picker.password.clear();
    state.share_picker.sync_from_fields();
    state.local_user_controls.clear();

    had_any
}
