//! Modal dialog composition for the Rune shell.

mod bookmarks;
mod identity;
mod moderation;
mod settings;
mod setup_wizard;
mod share_picker;
mod tofu;

use rune::El;

use super::super::AppState;
use super::context_menu;

pub(super) fn render(s: &AppState) -> Vec<El> {
    if let Some(wizard) = setup_wizard::render(s) {
        return vec![wizard];
    }
    if let Some(el) = identity::render(s) {
        return vec![el];
    }
    if let Some(settings) = settings::render(s) {
        return vec![settings];
    }
    let mut modals = Vec::new();
    if let Some(el) = tofu::render(s) {
        modals.push(el);
    }
    if let Some(el) = bookmarks::render(s) {
        modals.push(el);
    }
    if let Some(el) = moderation::render(s) {
        modals.push(el);
    }
    if let Some(el) = share_picker::render(s) {
        modals.push(el);
    }
    if let Some(el) = context_menu::render(s) {
        modals.push(el);
    }
    modals
}
