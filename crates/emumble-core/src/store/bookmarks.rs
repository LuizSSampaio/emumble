use super::ConfigStore;
use crate::config::{BookmarksStore, ServerBookmark};
use crate::error::Result;
use crate::ids::ServerId;

// -----------------------------------------------------------------------
// Server Bookmarks (F12)
// -----------------------------------------------------------------------

impl ConfigStore {
    pub fn bookmarks(&self) -> &[ServerBookmark] {
        self.bookmarks.list()
    }

    pub fn bookmarks_store(&self) -> &BookmarksStore {
        &self.bookmarks
    }

    pub fn bookmark(&self, id: &ServerId) -> Option<&ServerBookmark> {
        self.bookmarks.get(id)
    }

    pub fn add_bookmark(&mut self, bookmark: ServerBookmark) -> Result<()> {
        self.bookmarks.add(bookmark)
    }

    pub fn update_bookmark(&mut self, bookmark: ServerBookmark) -> Result<()> {
        self.bookmarks.update(bookmark)
    }

    pub fn remove_bookmark(&mut self, id: &ServerId) -> Result<ServerBookmark> {
        self.bookmarks.remove(id)
    }

    pub fn reorder_bookmarks(&mut self, ordered_ids: &[ServerId]) -> Result<()> {
        self.bookmarks.reorder_by_ids(ordered_ids)
    }

    pub fn move_bookmark(&mut self, from: usize, to: usize) -> Result<()> {
        self.bookmarks.move_index(from, to)
    }
}
