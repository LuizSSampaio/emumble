//! Channel tree, user context menu, local overrides, and moderation UI actions.

use emumble_core::AdminUserAction;

use super::super::models::{ChatTab, ContextMenuState, ContextTarget};
use super::{AppState, UiAction};

mod moderation;

const MAX_LOCAL_GAIN_MILLIS: u16 = 2_000;

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::ToggleChannelExpanded(channel_id) => {
            state.channel_tree.toggle_expanded(channel_id);
            true
        }
        UiAction::SetChannelExpanded {
            channel_id,
            expanded,
        } => state.channel_tree.set_expanded(channel_id, expanded),
        UiAction::SelectChannel(channel_id) => {
            if state.channel_tree.selected_channel == Some(channel_id) {
                false
            } else {
                state.channel_tree.selected_channel = Some(channel_id);
                true
            }
        }
        UiAction::JoinChannel(channel_id) => {
            state.channel_tree.selected_channel = Some(channel_id);
            state.queue_command(emumble_core::BackendCommand::JoinChannel { channel_id });
            true
        }
        UiAction::ShowChannelInfo(channel_id) => {
            state.context_menu = None;
            state.channel_tree.context_menu = None;
            let changed = state.channel_tree.info_channel != Some(channel_id);
            state.channel_tree.info_channel = Some(channel_id);
            changed
        }
        UiAction::CloseChannelInfo => state.channel_tree.info_channel.take().is_some(),
        UiAction::OpenContextMenu(target) => open_context_menu(state, target, [0.0, 0.0]),
        UiAction::OpenContextMenuAt { target, position } => {
            open_context_menu(state, target, position)
        }
        UiAction::CloseContextMenu => {
            state.context_menu.take().is_some() || state.channel_tree.context_menu.take().is_some()
        }
        UiAction::SetLocalUserVolume {
            session,
            gain_millis,
        } => {
            let gain = gain_millis.min(MAX_LOCAL_GAIN_MILLIS);
            let control = state.local_user_controls.entry(session).or_default();
            if control.gain_millis == gain {
                return false;
            }
            control.gain_millis = gain;
            let user = state.user_key_for(session);
            state.queue_command(emumble_core::BackendCommand::SetParticipantGainMillis {
                user,
                gain_millis: gain,
            });
            true
        }
        UiAction::SetLocalUserMuted { session, muted } => {
            let control = state.local_user_controls.entry(session).or_default();
            if control.muted == muted {
                return false;
            }
            control.muted = muted;
            let user = state.user_key_for(session);
            state.queue_command(emumble_core::BackendCommand::SetParticipantMuted { user, muted });
            true
        }
        UiAction::ToggleLocalUserMuted(session) => {
            let next = !state
                .local_user_controls
                .get(&session)
                .copied()
                .unwrap_or_default()
                .muted;
            dispatch(
                state,
                UiAction::SetLocalUserMuted {
                    session,
                    muted: next,
                },
            )
        }
        UiAction::RequestUserStats {
            session,
            stats_only,
        } => {
            state.queue_command(emumble_core::BackendCommand::RequestUserStats {
                session,
                stats_only,
            });
            true
        }
        UiAction::OpenPrivateChat(session) => {
            state.context_menu = None;
            state.channel_tree.context_menu = None;
            state.chat.switch_tab(ChatTab::Private(session))
        }
        UiAction::AdminSetMute { session, muted } => {
            moderation::admin_action(state, session, AdminUserAction::SetMute(muted))
        }
        UiAction::AdminSetDeaf { session, deaf } => {
            moderation::admin_action(state, session, AdminUserAction::SetDeaf(deaf))
        }
        UiAction::AdminSetPrioritySpeaker { session, enabled } => {
            moderation::admin_action(state, session, AdminUserAction::SetPrioritySpeaker(enabled))
        }
        UiAction::AdminSetSuppress {
            session,
            suppressed,
        } => moderation::admin_action(state, session, AdminUserAction::SetSuppress(suppressed)),
        UiAction::AdminMoveToChannel {
            session,
            channel_id,
        } => moderation::move_user_to_channel(state, session, channel_id),
        UiAction::AdminRegisterUser { session } => {
            moderation::admin_action(state, session, AdminUserAction::Register)
        }
        UiAction::AdminKick { session, reason } => {
            state.queue_command(emumble_core::BackendCommand::KickUser { session, reason });
            true
        }
        UiAction::AdminBan { session, reason } => {
            state.queue_command(emumble_core::BackendCommand::BanUser { session, reason });
            true
        }
        UiAction::OpenKickBanDialog { session, ban } => {
            moderation::open_kick_ban(state, session, ban)
        }
        UiAction::SubmitKickBanDialog => moderation::submit_kick_ban(state),
        UiAction::CloseKickBanDialog => state.moderation.kick_ban.take().is_some(),
        UiAction::OpenChannelEditor(channel_id) => {
            moderation::open_channel_editor(state, channel_id, None)
        }
        UiAction::OpenChannelEditorIn(parent_id) => {
            moderation::open_channel_editor(state, None, Some(parent_id))
        }
        UiAction::RemoveChannel(channel_id) => moderation::remove_channel(state, channel_id),
        UiAction::SubmitChannelEditor => moderation::submit_channel_editor(state),
        UiAction::ToggleChannelEditorTemporary => {
            let Some(editor) = state.moderation.channel_editor.as_mut() else {
                return false;
            };
            editor.temporary = !editor.temporary;
            editor.error = None;
            true
        }
        UiAction::CloseChannelEditor => state.moderation.channel_editor.take().is_some(),
        UiAction::OpenMoveUserDialog { session } => moderation::open_move_user(state, session),
        UiAction::CloseMoveUserDialog => moderation::close_move_user(state),
        UiAction::OpenBanList => moderation::open_ban_list(state),
        UiAction::CloseBanList => moderation::close_ban_list(state),
        UiAction::ReplaceBanList(bans) => moderation::replace_ban_list(state, bans),
        UiAction::RemoveBanEntry(index) => moderation::remove_ban_entry(state, index),
        _ => unreachable!("non-tree action routed to actions::tree"),
    }
}

fn open_context_menu(state: &mut AppState, target: ContextTarget, position: [f32; 2]) -> bool {
    let menu = ContextMenuState::new(target, position);
    state.context_menu = Some(menu);
    state.channel_tree.context_menu = Some(menu);
    true
}
