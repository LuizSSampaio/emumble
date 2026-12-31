//! Moderation modal composition: kick/ban, ban list, channel editor, and move user.

mod ban_list;
mod channel_editor;
mod kick_ban;
mod move_user;

use rune::El;

use crate::state::AppState;

pub(super) fn render(s: &AppState) -> Option<El> {
    if let Some(dialog) = &s.moderation.kick_ban {
        return Some(kick_ban::render(dialog));
    }
    if s.moderation.ban_list_open {
        return Some(ban_list::render(s));
    }
    if let Some(editor) = &s.moderation.channel_editor {
        return Some(channel_editor::render(editor));
    }
    s.moderation
        .move_user
        .as_ref()
        .map(|dialog| move_user::render(s, dialog))
}
