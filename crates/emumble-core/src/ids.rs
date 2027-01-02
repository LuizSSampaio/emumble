//! Validated, canonical identifier types shared across persistence and domain crates.

mod endpoint_key;
mod user_key;

#[cfg(test)]
mod tests;

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{EmumbleError, Result};

pub use endpoint_key::ServerEndpointKey;
pub use user_key::{UserKey, UserOverrideKey};

fn validate_safe_ascii_id(kind: &str, raw: &str) -> Result<String> {
    if raw.is_empty() {
        return Err(EmumbleError::validation(format!("{kind} cannot be empty")));
    }
    if !raw
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(EmumbleError::validation(format!(
            "{kind} must contain only ASCII letters, digits, '_', or '-': {raw:?}"
        )));
    }
    Ok(raw.to_owned())
}

macro_rules! define_safe_ascii_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String")]
        pub struct $name(String);

        impl $name {
            pub fn new(raw: impl AsRef<str>) -> Result<Self> {
                validate_safe_ascii_id(stringify!($name), raw.as_ref()).map(Self)
            }

            pub fn parse(raw: &str) -> Result<Self> {
                Self::new(raw)
            }

            pub fn new_v4() -> Self {
                Self(uuid::Uuid::new_v4().hyphenated().to_string())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            pub fn into_inner(self) -> String {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl FromStr for $name {
            type Err = EmumbleError;

            fn from_str(s: &str) -> Result<Self> {
                Self::parse(s)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = EmumbleError;

            fn try_from(value: String) -> Result<Self> {
                Self::new(value)
            }
        }

        impl TryFrom<&str> for $name {
            type Error = EmumbleError;

            fn try_from(value: &str) -> Result<Self> {
                Self::parse(value)
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> Self {
                id.0
            }
        }
    };
}

define_safe_ascii_id!(
    /// Safe filename-compatible identifier for a managed client TLS identity.
    IdentityId
);

define_safe_ascii_id!(
    /// Stable identifier for a saved Mumble server bookmark.
    ServerId
);
