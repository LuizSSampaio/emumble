//! Admin actions: channel create/edit/remove, kick/ban, move user, and ban list.

use emumble_core::{AdminUserAction, BackendCommand, ChannelCreateSpec, ChannelEditSpec};

use super::super::super::models::{ChannelEditorState, KickBanDialog, MoveUserDialog};
use super::super::AppState;

pub(super) fn open_channel_editor(
    state: &mut AppState,
    editing_channel: Option<u32>,
    parent_override: Option<u32>,
) -> bool {
    let editor = match editing_channel.and_then(|id| state.channels.get(&id)) {
        Some(channel) => ChannelEditorState::new(
            Some(channel.id),
            channel.parent_id.unwrap_or(0),
            channel.name.clone(),
            plain_description(channel),
            channel.temporary,
            channel.position,
            (channel.max_users > 0).then_some(channel.max_users),
        ),
        None => ChannelEditorState::new(
            None,
            parent_override.unwrap_or_else(|| state.current_channel_id().unwrap_or(0)),
            String::new(),
            String::new(),
            false,
            0,
            None,
        ),
    };
    state.moderation.channel_editor = Some(editor);
    state.context_menu = None;
    state.channel_tree.context_menu = None;
    true
}

fn plain_description(channel: &emumble_core::MumbleChannel) -> String {
    channel
        .description_spans
        .iter()
        .flat_map(|block| block.spans.iter())
        .map(|span| span.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn submit_channel_editor(state: &mut AppState) -> bool {
    let Some(editor) = state.moderation.channel_editor.as_mut() else {
        return false;
    };
    editor.collect_fields();
    let name = editor.name.trim().to_owned();
    if name.is_empty() {
        editor.error = Some("channel name cannot be empty".to_owned());
        return false;
    }
    let position = match editor.parse_position() {
        Ok(position) => position,
        Err(error) => {
            editor.error = Some(error);
            return false;
        }
    };
    let max_users = match editor.parse_max_users() {
        Ok(max_users) => max_users,
        Err(error) => {
            editor.error = Some(error);
            return false;
        }
    };
    let description =
        (!editor.description.trim().is_empty()).then(|| editor.description.trim().to_owned());
    let editing_channel = editor.editing_channel;
    let parent_id = editor.parent_id;
    let temporary = editor.temporary;
    let cmd = match editing_channel {
        Some(channel_id) => BackendCommand::EditChannel(ChannelEditSpec {
            channel_id,
            name: Some(name),
            description,
            position: Some(position),
            max_users,
            links_add: Vec::new(),
            links_remove: Vec::new(),
        }),
        None => BackendCommand::CreateChannel(ChannelCreateSpec {
            parent_id,
            name,
            description,
            temporary,
            position,
            max_users,
        }),
    };
    state.queue_command(cmd);
    state.moderation.channel_editor = None;
    true
}

pub(super) fn remove_channel(state: &mut AppState, channel_id: u32) -> bool {
    if channel_id == 0 {
        return false;
    }
    state.context_menu = None;
    state.channel_tree.context_menu = None;
    state.queue_command(BackendCommand::RemoveChannel { channel_id });
    true
}

pub(super) fn admin_action(state: &mut AppState, session: u32, action: AdminUserAction) -> bool {
    state.context_menu = None;
    state.channel_tree.context_menu = None;
    state.queue_command(BackendCommand::AdminUser { session, action });
    true
}

pub(super) fn open_kick_ban(state: &mut AppState, session: u32, ban: bool) -> bool {
    let username = state
        .users
        .get(&session)
        .map(|u| u.name.clone())
        .unwrap_or_else(|| format!("session-{session}"));
    state.context_menu = None;
    state.channel_tree.context_menu = None;
    state.moderation.kick_ban = Some(KickBanDialog::new(session, username, ban));
    true
}

pub(super) fn submit_kick_ban(state: &mut AppState) -> bool {
    let Some(dialog) = state.moderation.kick_ban.as_mut() else {
        return false;
    };
    dialog.collect_fields();
    let reason = dialog.reason.trim().to_owned();
    if reason.is_empty() && dialog.ban {
        dialog.error = Some("a reason is required for bans".to_owned());
        return false;
    }
    let session = dialog.session;
    let is_ban = dialog.ban;
    let cmd = if is_ban {
        BackendCommand::BanUser {
            session,
            reason: (!reason.is_empty()).then_some(reason),
        }
    } else {
        BackendCommand::KickUser {
            session,
            reason: (!reason.is_empty()).then_some(reason),
        }
    };
    state.queue_command(cmd);
    state.moderation.kick_ban = None;
    true
}

pub(super) fn open_move_user(state: &mut AppState, session: u32) -> bool {
    let Some(user) = state.users.get(&session) else {
        return false;
    };
    state.context_menu = None;
    state.channel_tree.context_menu = None;
    state.moderation.move_user = Some(MoveUserDialog {
        session,
        username: user.name.clone(),
        current_channel: user.channel_id,
    });
    true
}

pub(super) fn close_move_user(state: &mut AppState) -> bool {
    state.moderation.move_user.take().is_some()
}

pub(super) fn move_user_to_channel(state: &mut AppState, session: u32, channel_id: u32) -> bool {
    state.context_menu = None;
    state.channel_tree.context_menu = None;
    state.moderation.move_user = None;
    state.queue_command(BackendCommand::AdminUser {
        session,
        action: AdminUserAction::MoveToChannel(channel_id),
    });
    true
}

pub(super) fn open_ban_list(state: &mut AppState) -> bool {
    state.context_menu = None;
    state.channel_tree.context_menu = None;
    state.moderation.ban_list_open = true;
    state.moderation.ban_list_draft = state.ban_list.clone();
    state.queue_command(BackendCommand::QueryBanList);
    true
}

pub(super) fn close_ban_list(state: &mut AppState) -> bool {
    let had = state.moderation.ban_list_open;
    state.moderation.ban_list_open = false;
    had
}

pub(super) fn replace_ban_list(
    state: &mut AppState,
    bans: Vec<emumble_core::MumbleBanEntry>,
) -> bool {
    state.ban_list = bans.clone();
    state.moderation.ban_list_draft = bans.clone();
    state.queue_command(BackendCommand::ReplaceBanList { bans });
    true
}

pub(super) fn remove_ban_entry(state: &mut AppState, index: usize) -> bool {
    if index >= state.moderation.ban_list_draft.len() {
        return false;
    }
    state.moderation.ban_list_draft.remove(index);
    true
}
