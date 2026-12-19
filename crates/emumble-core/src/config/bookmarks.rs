use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::CURRENT_SCHEMA_VERSION;
use crate::config::migration::{
    LoadedVersioned, load_toml_versioned, noop_toml_migration, parse_toml_versioned,
    serialize_toml_pretty,
};
use crate::error::{EmumbleError, Result};
use crate::ids::{IdentityId, ServerEndpointKey, ServerId};
use crate::storage::{self, FileSensitivity};

/// Default TCP/UDP port for Mumble servers.
pub const DEFAULT_MUMBLE_PORT: u16 = 64738;

fn default_port() -> u16 {
    DEFAULT_MUMBLE_PORT
}

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

struct RedactedTokens(usize);

impl fmt::Debug for RedactedTokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 == 0 {
            f.write_str("[]")
        } else {
            write!(f, "[REDACTED; count={}]", self.0)
        }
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
        if self.label.chars().any(char::is_control) {
            return Err(EmumbleError::validation(
                "bookmark label cannot contain control characters",
            ));
        }
        if self.username.chars().any(char::is_control) {
            return Err(EmumbleError::validation(
                "bookmark username cannot contain control characters",
            ));
        }
        Ok(())
    }
}

impl fmt::Debug for ServerBookmark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redacted_password = self.password.as_ref().map(|_| "[REDACTED]");
        f.debug_struct("ServerBookmark")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &redacted_password)
            .field("access_tokens", &RedactedTokens(self.access_tokens.len()))
            .field("identity_id", &self.identity_id)
            .field("auto_connect", &self.auto_connect)
            .field("last_channel", &self.last_channel)
            .finish()
    }
}

/// Versioned on-disk container for ordered server bookmarks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarksFile {
    // Declared first so TOML emits `schema_version` before `[[bookmarks]]`.
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub bookmarks: Vec<ServerBookmark>,
}

impl Default for BookmarksFile {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            bookmarks: Vec::new(),
        }
    }
}

impl BookmarksFile {
    /// Validates the file schema version, each bookmark, and unique bookmark IDs.
    pub fn validate(&self) -> Result<()> {
        if self.schema_version > CURRENT_SCHEMA_VERSION {
            return Err(EmumbleError::UnsupportedSchemaVersion {
                found: self.schema_version,
                max_supported: CURRENT_SCHEMA_VERSION,
            });
        }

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

#[cfg(test)]
mod tests {
    use super::*;

    fn make_bookmark(id: &str, label: &str, host: &str) -> ServerBookmark {
        ServerBookmark {
            id: ServerId::parse(id).expect("valid id"),
            label: label.to_owned(),
            host: host.to_owned(),
            port: DEFAULT_MUMBLE_PORT,
            username: "alice".to_owned(),
            password: None,
            access_tokens: Vec::new(),
            identity_id: None,
            auto_connect: false,
            last_channel: None,
        }
    }

    #[test]
    fn default_port_and_bookmark_new_defaults() {
        assert_eq!(DEFAULT_MUMBLE_PORT, 64738);
        let bm = ServerBookmark::new("Main", "mumble.example.com", "alice").expect("new bookmark");
        assert_eq!(bm.port, DEFAULT_MUMBLE_PORT);
        assert_eq!(bm.label, "Main");
        assert_eq!(bm.host, "mumble.example.com");
        assert_eq!(bm.username, "alice");
        assert_eq!(bm.password, None);
        assert!(bm.access_tokens.is_empty());
        assert_eq!(bm.identity_id, None);
        assert!(!bm.auto_connect);
        assert_eq!(bm.last_channel, None);

        assert!(ServerBookmark::new("Bad", "   ", "alice").is_err());
        assert!(ServerBookmark::new("Bad\n", "example.com", "alice").is_err());
        assert!(ServerBookmark::new("Bad", "example.com", "alice\0").is_err());
    }

    #[test]
    fn full_toml_and_json_roundtrip_and_option_omission() {
        let mut store = BookmarksStore::new();
        let mut full = make_bookmark("srv-1", "Café 🎙️ Server", "Example.COM");
        full.port = 1;
        full.username = "Usuário_Ü".to_owned();
        full.password = Some("s3cr3t-pw".to_owned());
        full.access_tokens = vec!["tok-a".to_owned(), "tok-b".to_owned()];
        full.identity_id = Some(IdentityId::parse("desktop-1").expect("valid identity id"));
        full.auto_connect = true;
        full.last_channel = Some(vec!["Root".to_owned(), "Lobby/A".to_owned()]);

        let mut empty_chan = make_bookmark("srv-2", "日本語サーバー", "[::1]");
        empty_chan.port = 65535;
        empty_chan.last_channel = Some(Vec::new());

        let minimal = make_bookmark("srv-3", "Minimal", "127.0.0.1");

        store.add(full.clone()).expect("add full");
        store.add(empty_chan).expect("add empty_chan");
        store.add(minimal).expect("add minimal");

        let toml_text = store
            .to_toml_string(Path::new("bookmarks.toml"))
            .expect("serialize toml");
        let ver_pos = toml_text
            .find("schema_version = 1")
            .expect("version header");
        let bm_pos = toml_text.find("[[bookmarks]]").expect("bookmarks table");
        assert!(ver_pos < bm_pos, "toml_text=\n{toml_text}");

        let loaded = BookmarksStore::from_toml_str(&toml_text, Path::new("bookmarks.toml"))
            .expect("deserialize toml");
        assert!(!loaded.migrated);
        assert_eq!(loaded.value, store);

        // Option::None fields are omitted from both TOML and JSON.
        let mut only_min = BookmarksStore::new();
        only_min
            .add(make_bookmark("srv-min", "Min", "example.com"))
            .expect("add min");
        let min_toml = only_min
            .to_toml_string(Path::new("bookmarks.toml"))
            .expect("min toml");
        assert!(!min_toml.contains("password"), "min_toml=\n{min_toml}");
        assert!(!min_toml.contains("identity_id"), "min_toml=\n{min_toml}");
        assert!(!min_toml.contains("last_channel"), "min_toml=\n{min_toml}");

        let min_json = serde_json::to_string(only_min.as_file()).expect("min json");
        assert!(!min_json.contains("password"), "min_json={min_json}");
        assert!(!min_json.contains("identity_id"), "min_json={min_json}");
        assert!(!min_json.contains("last_channel"), "min_json={min_json}");

        let json_full = serde_json::to_string(store.as_file()).expect("json full");
        let decoded_file: BookmarksFile =
            serde_json::from_str(&json_full).expect("decode json full");
        assert_eq!(decoded_file, *store.as_file());
    }

    #[test]
    fn v0_migration_defaults_unknown_fields_and_invalid_loads() {
        let v0 = "[[bookmarks]]\nid = \"srv-a\"\nhost = \"voice.example.com\"\nfuture = true\n";
        let loaded = BookmarksStore::from_toml_str(v0, Path::new("bookmarks.toml"))
            .expect("v0 bookmark migrates");
        assert!(loaded.migrated);
        assert_eq!(loaded.source_version, 0);
        assert_eq!(loaded.value.schema_version(), CURRENT_SCHEMA_VERSION);
        let bm = loaded
            .value
            .get(&ServerId::parse("srv-a").expect("id"))
            .expect("present");
        assert_eq!(bm.port, DEFAULT_MUMBLE_PORT);
        assert_eq!(bm.label, "");
        assert_eq!(bm.username, "");
        assert_eq!(bm.password, None);
        assert!(bm.access_tokens.is_empty());
        assert_eq!(bm.identity_id, None);
        assert!(!bm.auto_connect);
        assert_eq!(bm.last_channel, None);

        let explicit_zero =
            "schema_version = 0\n[[bookmarks]]\nid = \"srv-z\"\nhost = \"a.test\"\n";
        let z = BookmarksStore::from_toml_str(explicit_zero, Path::new("bookmarks.toml"))
            .expect("explicit 0 migrates");
        assert!(z.migrated);
        assert_eq!(z.source_version, 0);

        for bad_parse in [
            "schema_version = 1\n[[bookmarks]]\nhost = \"no-id.test\"\n",
            "schema_version = 1\n[[bookmarks]]\nid = \"no-host\"\n",
            "schema_version = 1\n[[bookmarks]]\nid = \"../evil\"\nhost = \"a.test\"\n",
            "schema_version = 1\n[[bookmarks]]\nid = \"ok\"\nhost = \"a.test\"\nidentity_id = \"../evil\"\n",
        ] {
            let err = BookmarksStore::from_toml_str(bad_parse, Path::new("bookmarks.toml"))
                .expect_err(&format!("expected parse error for {bad_parse:?}"));
            assert!(matches!(err, EmumbleError::ConfigParse { .. }));
        }

        for bad_domain in [
            "schema_version = 1\n[[bookmarks]]\nid = \"ok\"\nhost = \"a.test\"\nport = 0\n",
            "schema_version = 1\n[[bookmarks]]\nid = \"ok\"\nhost = \"   \"\n",
            "schema_version = 1\n[[bookmarks]]\nid = \"dup\"\nhost = \"a.test\"\n[[bookmarks]]\nid = \"dup\"\nhost = \"b.test\"\n",
        ] {
            let err = BookmarksStore::from_toml_str(bad_domain, Path::new("bookmarks.toml"))
                .expect_err(&format!("expected validation error for {bad_domain:?}"));
            assert!(matches!(err, EmumbleError::Validation(_)));
        }
    }

    #[test]
    fn crud_reorder_and_move_index_are_atomic() {
        let mut store = BookmarksStore::new();
        assert!(store.is_empty());
        assert_eq!(store.len(), 0);
        assert!(store.reorder_by_ids(&[]).is_ok());
        assert!(store.move_index(0, 0).is_err());

        let id1 = ServerId::parse("s1").expect("s1");
        let id2 = ServerId::parse("s2").expect("s2");
        let id3 = ServerId::parse("s3").expect("s3");
        let missing = ServerId::parse("missing").expect("missing");

        store
            .add(make_bookmark("s1", "One", "one.test"))
            .expect("add s1");
        store
            .add(make_bookmark("s2", "Two", "two.test"))
            .expect("add s2");
        store
            .add(make_bookmark("s3", "Three", "three.test"))
            .expect("add s3");
        assert_eq!(store.len(), 3);
        assert_eq!(store.list().len(), 3);
        assert_eq!(store.as_slice()[1].id, id2);

        // Duplicate id and invalid host fail atomically.
        assert!(matches!(
            store.add(make_bookmark("s2", "Dup", "dup.test")),
            Err(EmumbleError::Validation(_))
        ));
        assert!(matches!(
            store.add(make_bookmark("s4", "Bad", "bad host")),
            Err(EmumbleError::Validation(_))
        ));
        assert_eq!(store.len(), 3);

        // Update preserves position; invalid/missing update leaves store untouched.
        let mut updated = make_bookmark("s2", "Two Updated", "two2.test");
        updated.port = 12345;
        store.update(updated.clone()).expect("update s2");
        assert_eq!(store.as_slice()[1], updated);
        assert!(matches!(
            store.update(make_bookmark("missing", "X", "x.test")),
            Err(EmumbleError::NotFound(_))
        ));
        let mut bad_update = make_bookmark("s2", "Bad", "two2.test");
        bad_update.port = 0;
        assert!(matches!(
            store.update(bad_update),
            Err(EmumbleError::Validation(_))
        ));
        assert_eq!(store.get(&id2).expect("s2").label, "Two Updated");

        // reorder_by_ids failure cases preserve exact order.
        let ids = |s: &BookmarksStore| -> Vec<ServerId> {
            s.list().iter().map(|b| b.id.clone()).collect()
        };
        assert!(matches!(
            store.reorder_by_ids(&[id1.clone(), id2.clone()]),
            Err(EmumbleError::Validation(_))
        ));
        assert!(matches!(
            store.reorder_by_ids(&[id1.clone(), id2.clone(), id2.clone()]),
            Err(EmumbleError::Validation(_))
        ));
        assert!(matches!(
            store.reorder_by_ids(&[id1.clone(), id2.clone(), missing.clone()]),
            Err(EmumbleError::NotFound(_))
        ));
        assert_eq!(ids(&store), vec![id1.clone(), id2.clone(), id3.clone()]);

        // Valid reorder.
        store
            .reorder_by_ids(&[id3.clone(), id1.clone(), id2.clone()])
            .expect("reorder");
        assert_eq!(ids(&store), vec![id3.clone(), id1.clone(), id2.clone()]);

        // move_index cases.
        store.move_index(0, 2).expect("move 0->2");
        assert_eq!(ids(&store), vec![id1.clone(), id2.clone(), id3.clone()]);
        store.move_index(2, 0).expect("move 2->0");
        assert_eq!(ids(&store), vec![id3.clone(), id1.clone(), id2.clone()]);
        store.move_index(1, 2).expect("move 1->2");
        assert_eq!(ids(&store), vec![id3.clone(), id2.clone(), id1.clone()]);
        store.move_index(0, 1).expect("move 0->1");
        assert_eq!(ids(&store), vec![id2.clone(), id3.clone(), id1.clone()]);
        store.move_index(1, 1).expect("move noop");
        assert_eq!(ids(&store), vec![id2.clone(), id3.clone(), id1.clone()]);
        assert!(matches!(
            store.move_index(3, 0),
            Err(EmumbleError::Validation(_))
        ));
        assert!(matches!(
            store.move_index(0, 3),
            Err(EmumbleError::Validation(_))
        ));

        // remove preserves relative order.
        let removed = store.remove(&id3).expect("remove s3");
        assert_eq!(removed.id, id3);
        assert_eq!(ids(&store), vec![id2, id1]);
        assert!(matches!(
            store.remove(&missing),
            Err(EmumbleError::NotFound(_))
        ));
    }

    #[test]
    fn debug_redacts_password_and_access_tokens() {
        let mut bm = make_bookmark("srv-sec", "Secret Server", "secret.example.com");
        bm.password = Some("top-secret-pass".to_owned());
        bm.access_tokens = vec!["alpha-tok".to_owned(), "beta-tok".to_owned()];

        let mut store = BookmarksStore::new();
        store.add(bm.clone()).expect("add secret bookmark");

        for rendered in [
            format!("{bm:?}"),
            format!("{:?}", store.as_file()),
            format!("{store:?}"),
        ] {
            assert!(!rendered.contains("top-secret-pass"), "rendered={rendered}");
            assert!(!rendered.contains("alpha-tok"), "rendered={rendered}");
            assert!(!rendered.contains("beta-tok"), "rendered={rendered}");
            assert!(
                rendered.contains("Some(\"[REDACTED]\")"),
                "rendered={rendered}"
            );
            assert!(
                rendered.contains("[REDACTED; count=2]"),
                "rendered={rendered}"
            );
            assert!(rendered.contains("Secret Server"), "rendered={rendered}");
            assert!(
                rendered.contains("secret.example.com"),
                "rendered={rendered}"
            );
        }

        let mut empty_pw = make_bookmark("srv-empty", "Empty", "empty.example.com");
        empty_pw.password = Some(String::new());
        let empty_pw_fmt = format!("{empty_pw:?}");
        assert!(empty_pw_fmt.contains("Some(\"[REDACTED]\")"));
        assert!(empty_pw_fmt.contains("access_tokens: []"));

        let no_pw = make_bookmark("srv-none", "None", "none.example.com");
        let no_pw_fmt = format!("{no_pw:?}");
        assert!(no_pw_fmt.contains("password: None"));
        assert!(!no_pw_fmt.contains("[REDACTED]"));
    }

    #[test]
    fn save_and_load_roundtrip_and_endpoint_key() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("bookmarks.toml");

        let mut store = BookmarksStore::new();
        let mut bm = make_bookmark("srv-1", "Main", "  Example.COM  ");
        bm.password = Some("pw".to_owned());
        store.add(bm.clone()).expect("add");
        assert_eq!(
            bm.endpoint_key().expect("endpoint_key"),
            ServerEndpointKey::new("example.com", DEFAULT_MUMBLE_PORT).expect("key")
        );

        let v6 = make_bookmark("srv-v6", "V6", "[2001:0DB8::1]");
        assert_eq!(
            v6.endpoint_key().expect("v6 key").to_string(),
            "[2001:db8::1]:64738"
        );
        store.add(v6).expect("add v6");

        store.save_to_path(&path).expect("save bookmarks");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let loaded = BookmarksStore::load_from_path(&path).expect("load bookmarks");
        assert!(loaded.existed);
        assert!(!loaded.migrated);
        assert_eq!(loaded.value, store);
    }
}
