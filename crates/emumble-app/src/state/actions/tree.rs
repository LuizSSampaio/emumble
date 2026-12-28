//! Channel tree, user context menu, local overrides, and moderation UI actions.

use emumble_core::{AdminUserAction, BackendCommand, ChannelCreateSpec, ChannelEditSpec};

use super::super::models::{ChannelEditorState, ChatTab, ContextTarget, KickBanDialog};
use super::{AppState, UiAction};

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
            state.queue_command(BackendCommand::JoinChannel { channel_id });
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
            state.queue_command(BackendCommand::SetParticipantGainMillis {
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
            state.queue_command(BackendCommand::SetParticipantMuted { user, muted });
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
            state.queue_command(BackendCommand::RequestUserStats {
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
            admin_action(state, session, AdminUserAction::SetMute(muted))
        }
        UiAction::AdminSetDeaf { session, deaf } => {
            admin_action(state, session, AdminUserAction::SetDeaf(deaf))
        }
        UiAction::AdminSetPrioritySpeaker { session, enabled } => {
            admin_action(state, session, AdminUserAction::SetPrioritySpeaker(enabled))
        }
        UiAction::AdminSetSuppress {
            session,
            suppressed,
        } => admin_action(state, session, AdminUserAction::SetSuppress(suppressed)),
        UiAction::AdminMoveToChannel {
            session,
            channel_id,
        } => admin_action(state, session, AdminUserAction::MoveToChannel(channel_id)),
        UiAction::AdminRegisterUser { session } => {
            admin_action(state, session, AdminUserAction::Register)
        }
        UiAction::AdminKick { session, reason } => {
            state.queue_command(BackendCommand::KickUser { session, reason });
            true
        }
        UiAction::AdminBan { session, reason } => {
            state.queue_command(BackendCommand::BanUser { session, reason });
            true
        }
        UiAction::OpenKickBanDialog { session, ban } => {
            let username = state
                .users
                .get(&session)
                .map(|u| u.name.clone())
                .unwrap_or_else(|| format!("session-{session}"));
            state.moderation.kick_ban = Some(KickBanDialog {
                session,
                username,
                ban,
                reason: String::new(),
                duration_secs: None,
                ip_mask: None,
                error: None,
            });
            true
        }
        UiAction::SubmitKickBanDialog => submit_kick_ban(state),
        UiAction::CloseKickBanDialog => state.moderation.kick_ban.take().is_some(),
        UiAction::OpenChannelEditor(channel_id) => {
            let editor = match channel_id.and_then(|id| state.channels.get(&id)) {
                Some(channel) => ChannelEditorState {
                    editing_channel: Some(channel.id),
                    parent_id: channel.parent_id.unwrap_or(0),
                    name: channel.name.clone(),
                    description: channel
                        .description_spans
                        .iter()
                        .flat_map(|b| b.spans.iter())
                        .map(|s| s.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                    temporary: channel.temporary,
                    position: channel.position,
                    max_users: (channel.max_users > 0).then_some(channel.max_users),
                    error: None,
                },
                None => ChannelEditorState {
                    editing_channel: None,
                    parent_id: state.current_channel_id().unwrap_or(0),
                    name: String::new(),
                    description: String::new(),
                    temporary: false,
                    position: 0,
                    max_users: None,
                    error: None,
                },
            };
            state.moderation.channel_editor = Some(editor);
            true
        }
        UiAction::RemoveChannel(channel_id) => {
            state.queue_command(BackendCommand::RemoveChannel { channel_id });
            true
        }
        UiAction::SubmitChannelEditor => submit_channel_editor(state),
        UiAction::CloseChannelEditor => state.moderation.channel_editor.take().is_some(),
        UiAction::OpenBanList => {
            state.moderation.ban_list_open = true;
            state.moderation.ban_list_draft = state.ban_list.clone();
            state.queue_command(BackendCommand::QueryBanList);
            true
        }
        UiAction::CloseBanList => {
            let had = state.moderation.ban_list_open;
            state.moderation.ban_list_open = false;
            had
        }
        UiAction::ReplaceBanList(bans) => {
            state.ban_list = bans.clone();
            state.moderation.ban_list_draft = bans.clone();
            state.queue_command(BackendCommand::ReplaceBanList { bans });
            true
        }
        _ => unreachable!("non-tree action routed to actions::tree"),
    }
}

fn open_context_menu(state: &mut AppState, target: ContextTarget, position: [f32; 2]) -> bool {
    let menu = super::super::models::ContextMenuState::new(target, position);
    state.context_menu = Some(menu);
    state.channel_tree.context_menu = Some(menu);
    true
}

fn admin_action(state: &mut AppState, session: u32, action: AdminUserAction) -> bool {
    state.context_menu = None;
    state.channel_tree.context_menu = None;
    state.queue_command(BackendCommand::AdminUser { session, action });
    true
}

fn submit_kick_ban(state: &mut AppState) -> bool {
    let Some(dialog) = state.moderation.kick_ban.clone() else {
        return false;
    };
    if dialog.reason.trim().is_empty() && dialog.ban {
        if let Some(pending) = &mut state.moderation.kick_ban {
            pending.error = Some("a reason is required for bans".to_owned());
        }
        return false;
    }
    let reason = (!dialog.reason.trim().is_empty()).then(|| dialog.reason.trim().to_owned());
    let cmd = if dialog.ban {
        BackendCommand::BanUser {
            session: dialog.session,
            reason,
        }
    } else {
        BackendCommand::KickUser {
            session: dialog.session,
            reason,
        }
    };
    state.queue_command(cmd);
    state.moderation.kick_ban = None;
    true
}

fn submit_channel_editor(state: &mut AppState) -> bool {
    let Some(editor) = state.moderation.channel_editor.clone() else {
        return false;
    };
    if editor.name.trim().is_empty() {
        if let Some(pending) = &mut state.moderation.channel_editor {
            pending.error = Some("channel name cannot be empty".to_owned());
        }
        return false;
    }
    let description =
        (!editor.description.trim().is_empty()).then(|| editor.description.trim().to_owned());
    let cmd = match editor.editing_channel {
        Some(channel_id) => BackendCommand::EditChannel(ChannelEditSpec {
            channel_id,
            name: Some(editor.name.trim().to_owned()),
            description,
            position: Some(editor.position),
            max_users: editor.max_users,
            links_add: Vec::new(),
            links_remove: Vec::new(),
        }),
        None => BackendCommand::CreateChannel(ChannelCreateSpec {
            parent_id: editor.parent_id,
            name: editor.name.trim().to_owned(),
            description,
            temporary: editor.temporary,
            position: editor.position,
            max_users: editor.max_users,
        }),
    };
    state.queue_command(cmd);
    state.moderation.channel_editor = None;
    true
}
