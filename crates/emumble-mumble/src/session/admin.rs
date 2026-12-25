//! Mumble admin and moderation actions wrapping `mumble_client_protocol::Handle`.

use emumble_core::events::{AdminUserAction, ChannelCreateSpec, ChannelEditSpec, MumbleBanEntry};
use mumble_client_protocol::{Ban, Handle, proto};

use super::SessionError;
use super::mapping::parse_ban_entry;

pub fn kick_user(handle: &Handle, session: u32, reason: Option<&str>) -> Result<(), SessionError> {
    handle.remove_user(session, reason, false)?;
    Ok(())
}

pub fn ban_user(handle: &Handle, session: u32, reason: Option<&str>) -> Result<(), SessionError> {
    handle.remove_user(session, reason, true)?;
    Ok(())
}

pub fn query_ban_list(handle: &Handle) -> Result<(), SessionError> {
    handle.query_ban_list()?;
    Ok(())
}

pub fn replace_ban_list(handle: &Handle, entries: &[MumbleBanEntry]) -> Result<(), SessionError> {
    let bans: Vec<Ban> = entries
        .iter()
        .map(parse_ban_entry)
        .collect::<Result<Vec<_>, _>>()?;
    handle.send_ban_list(&bans)?;
    Ok(())
}

pub fn apply_admin_user_action(
    handle: &Handle,
    session: u32,
    action: AdminUserAction,
) -> Result<(), SessionError> {
    match action {
        AdminUserAction::SetMute(mute) => {
            handle.send_admin_user_state(proto::UserState {
                session: Some(session),
                mute: Some(mute),
                ..Default::default()
            })?;
        }
        AdminUserAction::SetDeaf(deaf) => {
            handle.send_admin_user_state(proto::UserState {
                session: Some(session),
                deaf: Some(deaf),
                mute: deaf.then_some(true),
                ..Default::default()
            })?;
        }
        AdminUserAction::SetSuppress(suppress) => {
            handle.send_admin_user_state(proto::UserState {
                session: Some(session),
                suppress: Some(suppress),
                ..Default::default()
            })?;
        }
        AdminUserAction::SetPrioritySpeaker(priority) => {
            handle.send_admin_user_state(proto::UserState {
                session: Some(session),
                priority_speaker: Some(priority),
                ..Default::default()
            })?;
        }
        AdminUserAction::MoveToChannel(channel_id) => {
            handle.move_user(session, channel_id)?;
        }
        AdminUserAction::Register => {
            handle.send_admin_user_state(proto::UserState {
                session: Some(session),
                user_id: Some(0),
                ..Default::default()
            })?;
        }
    }
    Ok(())
}

pub fn register_self(handle: &Handle) -> Result<(), SessionError> {
    handle.register_self()?;
    Ok(())
}

pub fn create_channel(handle: &Handle, spec: &ChannelCreateSpec) -> Result<(), SessionError> {
    if spec.name.trim().is_empty() {
        return Err(SessionError::Validation(
            "channel name must not be empty".to_owned(),
        ));
    }
    handle.send_channel_state(proto::ChannelState {
        channel_id: None,
        parent: Some(spec.parent_id),
        name: Some(spec.name.clone()),
        description: spec.description.clone(),
        temporary: Some(spec.temporary),
        position: Some(spec.position),
        max_users: spec.max_users,
        ..Default::default()
    })?;
    Ok(())
}

pub fn edit_channel(handle: &Handle, spec: &ChannelEditSpec) -> Result<(), SessionError> {
    if let Some(name) = spec.name.as_deref()
        && name.trim().is_empty()
    {
        return Err(SessionError::Validation(
            "channel name must not be empty".to_owned(),
        ));
    }
    handle.send_channel_state(proto::ChannelState {
        channel_id: Some(spec.channel_id),
        name: spec.name.clone(),
        description: spec.description.clone(),
        position: spec.position,
        max_users: spec.max_users,
        links_add: spec.links_add.clone(),
        links_remove: spec.links_remove.clone(),
        ..Default::default()
    })?;
    Ok(())
}

pub fn remove_channel(handle: &Handle, channel_id: u32) -> Result<(), SessionError> {
    if channel_id == 0 {
        return Err(SessionError::Validation(
            "cannot remove root channel 0".to_owned(),
        ));
    }
    handle.send_channel_remove(channel_id)?;
    Ok(())
}

pub fn update_registered_user(
    handle: &Handle,
    user_id: u32,
    name: Option<&str>,
) -> Result<(), SessionError> {
    if let Some(new_name) = name
        && new_name.trim().is_empty()
    {
        return Err(SessionError::Validation(
            "registered user name must not be empty".to_owned(),
        ));
    }
    handle.change_registered_user(user_id, name)?;
    Ok(())
}
