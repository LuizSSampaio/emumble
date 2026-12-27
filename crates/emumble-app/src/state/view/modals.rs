//! Modal dialog composition for the Rune shell.

mod bookmarks;
mod identity;
mod moderation;
mod settings;
mod share_picker;
mod tofu;

use rune::{El, col};

use super::super::AppState;
use super::context_menu;

pub(super) fn render(s: &AppState) -> El {
    let mut modals = col().key("modals-root").w_full().gap(8.0);
    if let Some(el) = tofu::render(s) {
        modals = modals.child(el);
    }
    if let Some(el) = bookmarks::render(s) {
        modals = modals.child(el);
    }
    if let Some(el) = settings::render(s) {
        modals = modals.child(el);
    }
    if let Some(el) = identity::render(s) {
        modals = modals.child(el);
    }
    if let Some(el) = moderation::render(s) {
        modals = modals.child(el);
    }
    if let Some(el) = share_picker::render(s) {
        modals = modals.child(el);
    }
    if let Some(el) = context_menu::render(s) {
        modals = modals.child(el);
    }
    modals
}
