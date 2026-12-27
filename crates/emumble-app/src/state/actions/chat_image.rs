//! Inline image chat message validation, encoding, command dispatch, and local echo.

use emumble_core::{BackendCommand, NoticeLevel};
use emumble_mumble::{MAX_CHAT_IMAGE_BYTES, image_message_html, sniff_image_mime};

use super::super::AppState;
use super::chat::{active_chat_target, local_echo_message};

pub(super) fn send_chat_image(state: &mut AppState, bytes: Vec<u8>) -> bool {
    if bytes.is_empty() || bytes.len() > MAX_CHAT_IMAGE_BYTES {
        state.push_notification(
            NoticeLevel::Warning,
            "Image is empty or exceeds the maximum supported size.".to_owned(),
        );
        return false;
    }
    let Some(mime) = sniff_image_mime(&bytes) else {
        state.push_notification(
            NoticeLevel::Warning,
            "Unsupported image format. Use PNG, JPEG, GIF, or WebP.".to_owned(),
        );
        return false;
    };
    let Some(html) = image_message_html(mime, &bytes) else {
        state.push_notification(
            NoticeLevel::Warning,
            "Image could not be encoded for chat.".to_owned(),
        );
        return false;
    };
    let limit = state
        .server_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.config.image_message_length)
        .filter(|&limit| limit > 0);
    if let Some(limit) = limit
        && html.chars().count() > limit as usize
    {
        state.push_notification(
            NoticeLevel::Warning,
            format!("Image message exceeds server limit of {limit} characters."),
        );
        return false;
    }
    let target = active_chat_target(state);
    let message = local_echo_message(state, target.clone(), html.clone());
    state.queue_command(BackendCommand::SendTextMessage { target, html });
    state.push_chat_message(message);
    true
}
