//! Server Bookmarks & Quick Connect popup and bookmark editor.

mod editor;
mod list;

use rune::El;

use super::super::super::AppState;

pub(super) fn render(s: &AppState) -> Option<El> {
    if s.bookmark_editor.is_some() {
        return editor::render(s);
    }
    if s.bookmarks_open {
        return list::render(s);
    }
    None
}
