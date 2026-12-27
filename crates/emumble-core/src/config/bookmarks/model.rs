use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::config::{CURRENT_SCHEMA_VERSION, ensure_supported_schema_version};
use crate::error::{EmumbleError, Result};
use crate::ids::{IdentityId, ServerEndpointKey, ServerId};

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
        if self.username.chars().any(char::is_control) {
            return Err(EmumbleError::validation(
                "bookmark saved username cannot contain control characters",
            ));
        }
        Ok(())
    }
}

impl fmt::Debug for ServerCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redacted_password = self.password.as_ref().map(|_| "[REDACTED]");
        f.debug_struct("ServerCredential")
            .field("username", &self.username)
            .field("password", &redacted_password)
            .finish()
    }
}

struct RedactedCredentials<'a>(&'a [ServerCredential]);

impl fmt::Debug for RedactedCredentials<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            f.write_str("[]")
        } else {
            write!(f, "[REDACTED; count={}]", self.0.len())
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
        for credential in &self.saved_credentials {
            credential.validate()?;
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
            .field(
                "saved_credentials",
                &RedactedCredentials(&self.saved_credentials),
            )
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
