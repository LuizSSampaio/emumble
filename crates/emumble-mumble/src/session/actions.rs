//! Standard Mumble user actions wrapping `mumble_client_protocol::Handle`.

use emumble_core::events::{ChatTarget, VoiceTargetChannelSpec};
use mumble_client_protocol::{Handle, TextTarget, VOICE_TARGET_MAX, proto};

use super::SessionError;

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
