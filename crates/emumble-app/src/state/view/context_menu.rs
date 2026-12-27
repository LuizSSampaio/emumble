//! Right-click context menus for users and channels with Mumble ACL permission gating.

use super::super::theme;
use rune::{Color, El, Icon};

use super::super::{AppState, ContextTarget, UiAction};
use super::icons;
use super::widgets::{card, icon_button};

mod channels;
mod users;

fn push_action(
    children: &mut Vec<El>,
    key: &str,
    label: &str,
    glyph: &'static Icon,
    color: Color,
    action: UiAction,
) {
    children.push(icon_button(
        key,
        &format!("{key}-icon"),
        label,
        glyph,
        color,
        action,
    ));
}

pub(super) fn render(s: &AppState) -> Option<El> {
    let menu = s.context_menu?;
    let mut children = Vec::new();
    match menu.target {
        ContextTarget::User(session) => users::render_user_menu(s, session, &mut children),
        ContextTarget::Channel(channel_id) => {
            channels::render_channel_menu(s, channel_id, &mut children)
        }
    }
    children.push(icon_button(
        "context-menu-close",
        "context-menu-close-icon",
        "Close Menu",
        &icons::CLOSE,
        theme::current_accent(2),
        UiAction::CloseContextMenu,
    ));
    Some(card("context-menu", "Context Menu", children))
}
