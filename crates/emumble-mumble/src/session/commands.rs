//! Standard Mumble user actions and admin commands wrapping `mumble_client_protocol::Handle`.

use emumble_core::events::{
    AdminUserAction, ChannelCreateSpec, ChannelEditSpec, ChatTarget, MumbleBanEntry,
    VoiceTargetChannelSpec,
};
use mumble_client_protocol::{Ban, Handle, TextTarget, VOICE_TARGET_MAX, proto};

use super::SessionError;
use super::mapping::parse_ban_entry;

pub fn join_channel(handle: &Handle, channel_id: u32) -> Result<(), SessionError> {
    handle.join_channel(channel_id)?;
    Ok(())
}

pub fn set_self_mute(handle: &Handle, mute: bool) -> Result<(), SessionError> {
    handle.set_self_mute(mute)?;
    Ok(())
}

pub fn set_self_deaf(handle: &Handle, deaf: bool) -> Result<(), SessionError> {
    handle.set_self_deaf(deaf)?;
    if !deaf {
        handle.set_self_mute(false)?;
    }
    Ok(())
}

pub fn set_comment(handle: &Handle, comment_html: &str) -> Result<(), SessionError> {
    handle.set_comment(comment_html.to_owned())?;
    Ok(())
}

pub fn request_user_stats(
    handle: &Handle,
    session: u32,
    stats_only: bool,
) -> Result<(), SessionError> {
    handle.request_user_stats(session, stats_only)?;
    Ok(())
}

pub fn query_user_list(handle: &Handle) -> Result<(), SessionError> {
    handle.query_user_list()?;
    Ok(())
}

/// Sends a text message while enforcing the server's configured length limit (if > 0).
///
/// Inline image messages use `image_message_length`; plain messages use `message_length`.
pub fn send_text(handle: &Handle, target: &ChatTarget, message: &str) -> Result<(), SessionError> {
    let (message_length, image_length) =
        handle.with_state(|s| (s.server.message_length, s.server.image_message_length));
    let max_length = max_message_length(message, message_length, image_length);
    send_text_with_limit(handle, target, message, max_length)
}

pub(crate) fn max_message_length(
    message: &str,
    message_length: Option<u32>,
    image_message_length: Option<u32>,
) -> Option<u32> {
    if crate::html::contains_image_message(message) {
        image_message_length.filter(|&limit| limit > 0)
    } else {
        message_length.filter(|&limit| limit > 0)
    }
}

/// Sends a text message enforcing an explicit `max_length` limit (`Some(0)` or `None` = unlimited).
pub fn send_text_with_limit(
    handle: &Handle,
    target: &ChatTarget,
    message: &str,
    max_length: Option<u32>,
) -> Result<(), SessionError> {
    if let Some(limit) = max_length.filter(|&l| l > 0) {
        let actual = message.chars().count();
        if actual > limit as usize {
            return Err(SessionError::MessageTooLong { limit, actual });
        }
    }
    let wire_target = TextTarget {
        sessions: target.sessions.clone(),
        channels: target.channels.clone(),
        trees: target.trees.clone(),
    };
    handle.send_text(&wire_target, message)?;
    Ok(())
}

pub fn query_permissions(handle: &Handle, channel_id: u32) -> Result<(), SessionError> {
    handle.query_permissions(channel_id)?;
    Ok(())
}

pub fn query_acl(handle: &Handle, channel_id: u32) -> Result<(), SessionError> {
    handle.query_acl(channel_id)?;
    Ok(())
}

pub fn set_access_tokens(handle: &Handle, tokens: Vec<String>) -> Result<(), SessionError> {
    handle.set_access_tokens(tokens)?;
    Ok(())
}

/// Configures (or clears if `sessions` and `channels` are both empty) whisper voice target `1..=30`.
pub fn send_voice_target(
    handle: &Handle,
    target_id: u8,
    sessions: &[u32],
    channels: &[VoiceTargetChannelSpec],
) -> Result<(), SessionError> {
    if target_id == 0 || target_id > VOICE_TARGET_MAX {
        return Err(SessionError::Validation(format!(
            "voice target id {target_id} out of range 1..={VOICE_TARGET_MAX}"
        )));
    }

    let mut targets = Vec::new();
    if !sessions.is_empty() {
        targets.push(proto::voice_target::Target {
            session: sessions.to_vec(),
            ..Default::default()
        });
    }
    for ch in channels {
        targets.push(proto::voice_target::Target {
            session: Vec::new(),
            channel_id: Some(ch.channel_id),
            group: ch.group.clone(),
            links: Some(ch.links),
            children: Some(ch.children),
        });
    }

    let msg = proto::VoiceTarget {
        id: Some(u32::from(target_id)),
        targets,
    };
    handle.send_voice_target(&msg)?;
    Ok(())
}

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

#[cfg(test)]
mod tests {
    use super::max_message_length;

    #[test]
    fn image_messages_use_image_length_limit() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];
        let image = crate::html::image_message_html("image/png", &png).expect("image html");
        assert_eq!(max_message_length("hello", Some(32), Some(512)), Some(32));
        assert_eq!(max_message_length(&image, Some(32), Some(512)), Some(512));
        assert_eq!(max_message_length(&image, Some(32), Some(0)), None);
        assert_eq!(max_message_length(&image, Some(32), None), None);
        assert_eq!(max_message_length("hello", Some(32), None), Some(32));
    }
}
