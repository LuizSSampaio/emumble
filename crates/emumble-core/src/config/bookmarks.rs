#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::migration::{
    LoadedVersioned, VersionedTomlStore, deserialize_non_null_schema_version, load_toml_versioned,
    noop_toml_migration, parse_toml_versioned, serialize_toml_pretty,
};
use crate::config::validation::reject_control_chars;
use crate::config::{CURRENT_SCHEMA_VERSION, ensure_supported_schema_version};
use crate::error::{EmumbleError, Result};
use crate::ids::{IdentityId, ServerEndpointKey, ServerId};
use crate::storage::{self, FileSensitivity};
use crate::util::{RedactedCount, fmt_redacted_opt};

/// Default TCP/UDP port for Mumble servers.
pub const DEFAULT_MUMBLE_PORT: u16 = 64738;

fn default_port() -> u16 {
    DEFAULT_MUMBLE_PORT
}

/// Saved username/password pair associated with a server bookmark.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerCredential {
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

impl ServerCredential {
    /// Creates a credential entry from a username and optional password.
    pub fn new(username: impl Into<String>, password: Option<String>) -> Self {
        Self {
            username: username.into(),
            password,
        }
    }

    /// Validates that the saved username contains no control characters.
    pub fn validate(&self) -> Result<()> {
        reject_control_chars("bookmark saved username", &self.username)
    }
}

impl fmt::Debug for ServerCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerCredential")
            .field("username", &self.username)
            .field("password", &fmt_redacted_opt(&self.password))
            .finish()
    }
}

/// Persisted server bookmark entry.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerBookmark {
    pub id: ServerId,
    #[serde(default)]
    pub label: String,
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "credentials")]
    pub saved_credentials: Vec<ServerCredential>,
    #[serde(default)]
    pub access_tokens: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_id: Option<IdentityId>,
    #[serde(default)]
    pub auto_connect: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_channel: Option<Vec<String>>,
}

impl ServerBookmark {
    /// Creates a new bookmark with a generated [`ServerId`] and [`DEFAULT_MUMBLE_PORT`].
    pub fn new(
        label: impl Into<String>,
        host: impl Into<String>,
        username: impl Into<String>,
    ) -> Result<Self> {
        let bookmark = Self {
            id: ServerId::new_v4(),
            label: label.into(),
            host: host.into(),
            port: DEFAULT_MUMBLE_PORT,
            username: username.into(),
            password: None,
            saved_credentials: Vec::new(),
            access_tokens: Vec::new(),
            identity_id: None,
            auto_connect: false,
            last_channel: None,
        };
        bookmark.validate()?;
        Ok(bookmark)
    }

    /// Returns the normalized [`ServerEndpointKey`] corresponding to `host` and `port`.
    pub fn endpoint_key(&self) -> Result<ServerEndpointKey> {
        ServerEndpointKey::new(&self.host, self.port)
    }

    /// Validates bookmark host, port, and control-character invariants.
    pub fn validate(&self) -> Result<()> {
        self.endpoint_key()?;
        reject_control_chars("bookmark label", &self.label)?;
        reject_control_chars("bookmark username", &self.username)?;
        for credential in &self.saved_credentials {
            credential.validate()?;
        }
        Ok(())
    }
}

impl fmt::Debug for ServerBookmark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerBookmark")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &fmt_redacted_opt(&self.password))
            .field(
                "saved_credentials",
                &RedactedCount(self.saved_credentials.len()),
            )
            .field("access_tokens", &RedactedCount(self.access_tokens.len()))
            .field("identity_id", &self.identity_id)
            .field("auto_connect", &self.auto_connect)
            .field("last_channel", &self.last_channel)
            .finish()
    }
}

/// Versioned on-disk container for ordered server bookmarks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawBookmarksFile")]
pub struct BookmarksFile {
    // Declared first so TOML emits `schema_version` before `[[bookmarks]]`.
    pub schema_version: u32,
    pub bookmarks: Vec<ServerBookmark>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawBookmarksFile {
    #[serde(deserialize_with = "deserialize_non_null_schema_version")]
    schema_version: Option<u32>,
    bookmarks: Vec<ServerBookmark>,
}

impl Default for BookmarksFile {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            bookmarks: Vec::new(),
        }
    }
}

impl TryFrom<RawBookmarksFile> for BookmarksFile {
    type Error = EmumbleError;

    fn try_from(raw: RawBookmarksFile) -> Result<Self> {
        ensure_supported_schema_version(raw.schema_version.unwrap_or(0))?;
        let file = Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            bookmarks: raw.bookmarks,
        };
        file.validate()?;
        Ok(file)
    }
}

impl VersionedTomlStore for BookmarksFile {
    const SENSITIVITY: FileSensitivity = FileSensitivity::Secret;

    fn validate_store(&self) -> Result<()> {
        self.validate()
    }
}

impl BookmarksFile {
    /// Validates the file schema version, each bookmark, and unique bookmark IDs.
    pub fn validate(&self) -> Result<()> {
        ensure_supported_schema_version(self.schema_version)?;

        let mut seen_ids = BTreeSet::new();
        for bookmark in &self.bookmarks {
            bookmark.validate()?;
            if !seen_ids.insert(&bookmark.id) {
                return Err(EmumbleError::validation(format!(
                    "duplicate bookmark id '{}'",
                    bookmark.id
                )));
            }
        }
        Ok(())
    }
}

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
        parse_toml_versioned::<BookmarksFile, _>(raw, path, noop_toml_migration)?
            .try_map(Self::from_file)
    }

    /// Loads and validates a versioned TOML bookmarks file read-only.
    pub fn load_from_path(path: &Path) -> Result<LoadedVersioned<Self>> {
        load_toml_versioned::<BookmarksFile, _>(path, noop_toml_migration)?.try_map(Self::from_file)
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
