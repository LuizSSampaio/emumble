//! Right-click context menus across the shell and unified Rune pop-up menu renderer.

use rune::El;

use super::super::{AppState, ContextTarget, UiAction};

mod channels;
mod chat_menu;
mod field_menu;
mod floating;
mod modals_menu;
mod popup;
mod shell_menu;
mod stage_menu;
mod tree_menu;
mod users;

pub(in crate::state::view) use chat_menu::{
    attach_inline_image_menu, attach_link_selection_menu, attach_message_selection_menu,
    message_plain_text,
};
pub(in crate::state::view) use field_menu::{attach_composer_menu, attach_text_edit_menu};
pub(super) use floating::{ContextMenuEntry, FloatingContextMenu};
pub(in crate::state::view) use shell_menu::attach_copyable_selection_menu;
pub(in crate::state::view) use stage_menu::attach_image_viewer_menu;

/// Attaches a right-click handler opening the app-managed floating context menu for `target`.
pub(in crate::state::view) fn attach(el: El, target: ContextTarget) -> El {
    el.on_secondary_press(
        move |s: &mut AppState, press: rune::PointerPress, tx: &mut rune::Tx| {
            if s.popup_menu.is_some() {
                tx.resolve_popup_menu(None);
            }
            s.dispatch(UiAction::OpenContextMenuAt {
                target: target.clone(),
                position: [press.x, press.y],
            });
        },
    )
}

pub(super) fn render(s: &AppState) -> Option<El> {
    if let Some(req) = s.popup_menu.as_ref().and_then(|p| p.request()) {
        return Some(popup::render(&req));
    }
    let menu = s.context_menu.as_ref()?;
    let mut context = FloatingContextMenu::new("context-menu", "Context Menu", menu.position);
    match &menu.target {
        ContextTarget::User(session) => users::populate_menu(s, *session, &mut context),
        ContextTarget::Channel(channel_id) => channels::populate_menu(s, *channel_id, &mut context),
        ContextTarget::ChannelTree => tree_menu::populate_menu(s, &mut context),
        ContextTarget::ChatTab(tab) => chat_menu::populate_tab(s, tab, &mut context),
        ContextTarget::ChatArea => chat_menu::populate_area(s, &mut context),
        ContextTarget::ChatMessage(idx) => chat_menu::populate_message(s, *idx, &mut context),
        ContextTarget::StreamCard(sid) => chat_menu::populate_stream_card(s, sid, &mut context),
        ContextTarget::VideoTile(sid) => stage_menu::populate_video_tile(s, sid, &mut context),
        ContextTarget::VideoStage => stage_menu::populate_video_stage(s, &mut context),
        ContextTarget::ServerStatus => shell_menu::populate_server_status(s, &mut context),
        ContextTarget::StatusBar => shell_menu::populate_status_bar(s, &mut context),
        ContextTarget::Notification(idx) => {
            shell_menu::populate_notification(s, *idx, &mut context)
        }
        ContextTarget::Toast(id) => shell_menu::populate_toast(s, *id, &mut context),
        ContextTarget::Bookmark(id) => modals_menu::populate_bookmark(s, id, &mut context),
        ContextTarget::BookmarkCredential { id, index } => {
            modals_menu::populate_bookmark_credential(s, id, *index, &mut context)
        }
        ContextTarget::TofuCert => modals_menu::populate_tofu_cert(s, &mut context),
        ContextTarget::Identity(id) => modals_menu::populate_identity(s, id, &mut context),
        ContextTarget::BanEntry(idx) => modals_menu::populate_ban_entry(s, *idx, &mut context),
        ContextTarget::ColorScheme { id, builtin } => {
            modals_menu::populate_color_scheme(s, id, *builtin, &mut context)
        }
        ContextTarget::ExternalLink { label, url } => {
            shell_menu::populate_external_link(label, url, &mut context)
        }
        ContextTarget::CopyableValue { label, value } => {
            shell_menu::populate_copyable_value(label, value, &mut context)
        }
        ContextTarget::LayoutTab {
            split_id,
            index,
            panel_id,
        } => shell_menu::populate_layout_tab(s, split_id, *index, panel_id, &mut context),
        ContextTarget::SummaryCard(kind) => {
            shell_menu::populate_summary_card(s, *kind, &mut context)
        }
    }
    Some(context.into_el(UiAction::CloseContextMenu))
}
