//! Right-click context menus for users and channels with Mumble ACL permission gating.

use rune::El;

use super::super::{AppState, ContextTarget, UiAction};

mod channels;
mod floating;
mod tree_menu;
mod users;

pub(super) use floating::{ContextMenuEntry, FloatingContextMenu};

pub(super) fn render(s: &AppState) -> Option<El> {
    let menu = s.context_menu?;
    let mut context = FloatingContextMenu::new("context-menu", "Context Menu", menu.position);
    match menu.target {
        ContextTarget::User(session) => users::populate_menu(s, session, &mut context),
        ContextTarget::Channel(channel_id) => channels::populate_menu(s, channel_id, &mut context),
        ContextTarget::ChannelTree => tree_menu::populate_menu(s, &mut context),
    }
    Some(context.into_el(UiAction::CloseContextMenu))
}
