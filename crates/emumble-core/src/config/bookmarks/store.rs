use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::model::{BookmarksFile, ServerBookmark};
use crate::config::migration::{
    LoadedVersioned, load_toml_versioned, noop_toml_migration, parse_toml_versioned,
    serialize_toml_pretty,
};
use crate::error::{EmumbleError, Result};
use crate::ids::ServerId;
use crate::storage::{self, FileSensitivity};

/// Ordered in-memory store for [`ServerBookmark`] entries with atomic validation and persistence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BookmarksStore {
    inner: BookmarksFile,
}

impl BookmarksStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_file(file: BookmarksFile) -> Result<Self> {
        file.validate()?;
        Ok(Self { inner: file })
    }

    pub fn schema_version(&self) -> u32 {
        self.inner.schema_version
    }

    pub fn as_file(&self) -> &BookmarksFile {
        &self.inner
    }

    pub fn to_file(&self) -> BookmarksFile {
        self.inner.clone()
    }

    pub fn list(&self) -> &[ServerBookmark] {
        &self.inner.bookmarks
    }

    pub fn as_slice(&self) -> &[ServerBookmark] {
        &self.inner.bookmarks
    }

    pub fn len(&self) -> usize {
        self.inner.bookmarks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.bookmarks.is_empty()
    }

    pub fn get(&self, id: &ServerId) -> Option<&ServerBookmark> {
        self.inner.bookmarks.iter().find(|b| &b.id == id)
    }

    /// Appends a validated bookmark, rejecting duplicate IDs without mutating `self`.
    pub fn add(&mut self, bookmark: ServerBookmark) -> Result<()> {
        bookmark.validate()?;
        if self.inner.bookmarks.iter().any(|b| b.id == bookmark.id) {
            return Err(EmumbleError::validation(format!(
                "duplicate bookmark id '{}'",
                bookmark.id
            )));
        }
        self.inner.bookmarks.push(bookmark);
        Ok(())
    }

    /// Replaces an existing bookmark in place while preserving list order.
    pub fn update(&mut self, bookmark: ServerBookmark) -> Result<()> {
        bookmark.validate()?;
        let slot = self
            .inner
            .bookmarks
            .iter_mut()
            .find(|b| b.id == bookmark.id)
            .ok_or_else(|| EmumbleError::not_found(format!("bookmark '{}'", bookmark.id)))?;
        *slot = bookmark;
        Ok(())
    }

    /// Removes a bookmark by ID, preserving the relative order of remaining entries.
    pub fn remove(&mut self, id: &ServerId) -> Result<ServerBookmark> {
        let idx = self
            .inner
            .bookmarks
            .iter()
            .position(|b| &b.id == id)
            .ok_or_else(|| EmumbleError::not_found(format!("bookmark '{id}'")))?;
        Ok(self.inner.bookmarks.remove(idx))
    }

    /// Atomically reorders all bookmarks to match `ordered_ids`.
    ///
    /// Fails without modifying `self` if `ordered_ids` has a different length,
    /// contains duplicate IDs, or references an unknown ID.
    pub fn reorder_by_ids(&mut self, ordered_ids: &[ServerId]) -> Result<()> {
        if ordered_ids.len() != self.inner.bookmarks.len() {
            return Err(EmumbleError::validation(format!(
                "reorder_by_ids expected {} ids, got {}",
                self.inner.bookmarks.len(),
                ordered_ids.len()
            )));
        }

        let mut index_by_id = BTreeMap::new();
        for (idx, bookmark) in self.inner.bookmarks.iter().enumerate() {
            index_by_id.insert(&bookmark.id, idx);
        }

        let mut seen = BTreeSet::new();
        let mut plan = Vec::with_capacity(ordered_ids.len());
        for id in ordered_ids {
            if !seen.insert(id) {
                return Err(EmumbleError::validation(format!(
                    "duplicate bookmark id '{id}' in reorder list"
                )));
            }
            let &idx = index_by_id
                .get(id)
                .ok_or_else(|| EmumbleError::not_found(format!("bookmark '{id}'")))?;
            plan.push(idx);
        }

        let mut slots: Vec<Option<ServerBookmark>> =
            self.inner.bookmarks.drain(..).map(Some).collect();
        let mut reordered = Vec::with_capacity(plan.len());
        for idx in plan {
            if let Some(item) = slots[idx].take() {
                reordered.push(item);
            }
        }
        self.inner.bookmarks = reordered;
        Ok(())
    }

    /// Moves the bookmark at index `from` so that it ends up at index `to`.
    pub fn move_index(&mut self, from: usize, to: usize) -> Result<()> {
        let len = self.inner.bookmarks.len();
        if from >= len || to >= len {
            return Err(EmumbleError::validation(format!(
                "bookmark index out of bounds: from={from}, to={to}, len={len}"
            )));
        }
        if from == to {
            return Ok(());
        }
        let item = self.inner.bookmarks.remove(from);
        self.inner.bookmarks.insert(to, item);
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        self.inner.validate()
    }

    /// Parses and validates a versioned TOML bookmarks document.
    pub fn from_toml_str(raw: &str, path: &Path) -> Result<LoadedVersioned<Self>> {
        let loaded = parse_toml_versioned::<BookmarksFile, _>(raw, path, noop_toml_migration)?;
        let store = Self::from_file(loaded.value)?;
        Ok(LoadedVersioned {
            value: store,
            source_version: loaded.source_version,
            migrated: loaded.migrated,
            existed: loaded.existed,
        })
    }

    /// Loads and validates a versioned TOML bookmarks file read-only.
    pub fn load_from_path(path: &Path) -> Result<LoadedVersioned<Self>> {
        let loaded = load_toml_versioned::<BookmarksFile, _>(path, noop_toml_migration)?;
        let store = Self::from_file(loaded.value)?;
        Ok(LoadedVersioned {
            value: store,
            source_version: loaded.source_version,
            migrated: loaded.migrated,
            existed: loaded.existed,
        })
    }

    /// Validates and serializes the bookmarks store as pretty-printed TOML.
    pub fn to_toml_string(&self, path: &Path) -> Result<String> {
        self.validate()?;
        serialize_toml_pretty(&self.inner, path)
    }

    /// Atomically writes bookmarks to `path` with [`FileSensitivity::Secret`] permissions.
    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        let content = self.to_toml_string(path)?;
        storage::write_atomic(path, content.as_bytes(), FileSensitivity::Secret)
    }
}
