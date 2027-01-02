use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize, Serializer};

use super::ServerId;
use crate::error::{EmumbleError, Result};

/// Stable identifier for a remote user on a Mumble server.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "RawUserKey")]
pub enum UserKey {
    CertHash(String),
    Name(String),
}

#[derive(Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
enum RawUserKey {
    CertHash(String),
    Name(String),
}

#[derive(Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
enum UserKeySer<'a> {
    CertHash(&'a str),
    Name(&'a str),
}

impl TryFrom<RawUserKey> for UserKey {
    type Error = EmumbleError;

    fn try_from(raw: RawUserKey) -> Result<Self> {
        match raw {
            RawUserKey::CertHash(hash) => Self::cert_hash(hash),
            RawUserKey::Name(name) => Self::name(name),
        }
    }
}

impl Serialize for UserKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let ser = match self {
            Self::CertHash(hash) => UserKeySer::CertHash(hash),
            Self::Name(name) => UserKeySer::Name(name),
        };
        ser.serialize(serializer)
    }
}

impl UserKey {
    pub fn cert_hash(hash: impl AsRef<str>) -> Result<Self> {
        let raw = hash.as_ref();
        if raw.is_empty() || raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(EmumbleError::validation(format!(
                "user certificate hash must be non-empty even-length hex: {raw:?}"
            )));
        }
        Ok(Self::CertHash(raw.to_ascii_lowercase()))
    }

    pub fn name(name: impl AsRef<str>) -> Result<Self> {
        let trimmed = name.as_ref().trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return Err(EmumbleError::validation(format!(
                "user name key must be non-empty and contain no control characters: {trimmed:?}"
            )));
        }
        Ok(Self::Name(trimmed.to_owned()))
    }

    pub fn canonicalized(&self) -> Result<Self> {
        match self {
            Self::CertHash(hash) => Self::cert_hash(hash),
            Self::Name(name) => Self::name(name),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::CertHash(hash) => hash,
            Self::Name(name) => name,
        }
    }

    pub fn is_cert_hash(&self) -> bool {
        matches!(self, Self::CertHash(_))
    }
}

impl fmt::Display for UserKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CertHash(hash) => write!(f, "cert:{hash}"),
            Self::Name(name) => write!(f, "name:{name}"),
        }
    }
}

impl FromStr for UserKey {
    type Err = EmumbleError;

    fn from_str(s: &str) -> Result<Self> {
        if let Some(hash) = s.strip_prefix("cert:") {
            Self::cert_hash(hash)
        } else if let Some(name) = s.strip_prefix("name:") {
            Self::name(name)
        } else {
            Err(EmumbleError::validation(format!(
                "user key must start with 'cert:' or 'name:': {s:?}"
            )))
        }
    }
}

impl AsRef<str> for UserKey {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

/// Composite lookup key for per-user local volume and mute overrides.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UserOverrideKey {
    pub server_id: ServerId,
    pub user: UserKey,
}

impl UserOverrideKey {
    pub fn new(server_id: ServerId, user: UserKey) -> Self {
        Self { server_id, user }
    }

    pub fn canonicalized(&self) -> Result<Self> {
        let server_id = ServerId::parse(self.server_id.as_str())?;
        let user = self.user.canonicalized()?;
        Ok(Self::new(server_id, user))
    }
}

impl fmt::Display for UserOverrideKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.server_id, self.user)
    }
}

impl FromStr for UserOverrideKey {
    type Err = EmumbleError;

    fn from_str(s: &str) -> Result<Self> {
        let (server_part, user_part) = s.split_once(':').ok_or_else(|| {
            EmumbleError::validation(format!(
                "user override key must use '<server_id>:<user_key>' format: {s:?}"
            ))
        })?;
        let server_id = ServerId::parse(server_part)?;
        let user = UserKey::from_str(user_part)?;
        Ok(Self::new(server_id, user))
    }
}

impl AsRef<ServerId> for UserOverrideKey {
    fn as_ref(&self) -> &ServerId {
        &self.server_id
    }
}
