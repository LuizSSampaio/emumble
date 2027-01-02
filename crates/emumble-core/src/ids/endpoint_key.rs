use std::fmt;
use std::net::Ipv6Addr;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{EmumbleError, Result};

/// Normalized `(host, port)` key used for TOFU certificate storage and connection endpoints.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawServerEndpointKey")]
pub struct ServerEndpointKey {
    pub host: String,
    pub port: u16,
}

#[derive(Deserialize)]
struct RawServerEndpointKey {
    host: String,
    port: u16,
}

impl TryFrom<RawServerEndpointKey> for ServerEndpointKey {
    type Error = EmumbleError;

    fn try_from(raw: RawServerEndpointKey) -> Result<Self> {
        Self::new(raw.host, raw.port)
    }
}

impl ServerEndpointKey {
    pub fn new(host: impl AsRef<str>, port: u16) -> Result<Self> {
        if port == 0 {
            return Err(EmumbleError::validation(
                "server endpoint port must be greater than 0",
            ));
        }

        let trimmed = host.as_ref().trim();
        if trimmed.is_empty() {
            return Err(EmumbleError::validation(
                "server endpoint host cannot be empty",
            ));
        }
        if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(EmumbleError::validation(format!(
                "server endpoint host cannot contain whitespace or control characters: {trimmed:?}"
            )));
        }
        if trimmed.contains('/') || trimmed.contains('\\') {
            return Err(EmumbleError::validation(format!(
                "server endpoint host cannot contain path separators: {trimmed:?}"
            )));
        }

        let normalized_host = if trimmed.starts_with('[') || trimmed.ends_with(']') {
            if !(trimmed.starts_with('[') && trimmed.ends_with(']')) {
                return Err(EmumbleError::validation(format!(
                    "mismatched IPv6 brackets in server endpoint host: {trimmed:?}"
                )));
            }
            let inner = &trimmed[1..trimmed.len() - 1];
            let addr = inner.parse::<Ipv6Addr>().map_err(|_| {
                EmumbleError::validation(format!(
                    "bracketed server endpoint host must be a valid IPv6 address: {trimmed:?}"
                ))
            })?;
            addr.to_string()
        } else if trimmed.contains(':') {
            let addr = trimmed.parse::<Ipv6Addr>().map_err(|_| {
                EmumbleError::validation(format!(
                    "server endpoint host containing ':' must be a valid IPv6 address: {trimmed:?}"
                ))
            })?;
            addr.to_string()
        } else {
            if trimmed.contains('[') || trimmed.contains(']') {
                return Err(EmumbleError::validation(format!(
                    "unexpected bracket in server endpoint host: {trimmed:?}"
                )));
            }
            if trimmed.starts_with('.') || trimmed.ends_with('.') || trimmed.contains("..") {
                return Err(EmumbleError::validation(format!(
                    "invalid dot placement in server endpoint host: {trimmed:?}"
                )));
            }
            trimmed.to_ascii_lowercase()
        };

        Ok(Self {
            host: normalized_host,
            port,
        })
    }

    pub fn canonicalized(&self) -> Result<Self> {
        Self::new(&self.host, self.port)
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl fmt::Display for ServerEndpointKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

fn parse_strict_port(port_str: &str, full_input: &str) -> Result<u16> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(EmumbleError::validation(format!(
            "invalid port in server endpoint {full_input:?}: {port_str:?}"
        )));
    }
    port_str.parse::<u16>().map_err(|_| {
        EmumbleError::validation(format!(
            "port out of range in server endpoint {full_input:?}: {port_str:?}"
        ))
    })
}

impl FromStr for ServerEndpointKey {
    type Err = EmumbleError;

    fn from_str(s: &str) -> Result<Self> {
        if s.is_empty() || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(EmumbleError::validation(format!(
                "invalid server endpoint string: {s:?}"
            )));
        }

        if let Some(after_open) = s.strip_prefix('[') {
            let (host_inner, port_str) = after_open.split_once("]:").ok_or_else(|| {
                EmumbleError::validation(format!(
                    "bracketed server endpoint must use '[ipv6]:port' format: {s:?}"
                ))
            })?;
            let addr = host_inner.parse::<Ipv6Addr>().map_err(|_| {
                EmumbleError::validation(format!("invalid IPv6 address in server endpoint: {s:?}"))
            })?;
            let port = parse_strict_port(port_str, s)?;
            Self::new(addr.to_string(), port)
        } else {
            let (host_part, port_str) = s.rsplit_once(':').ok_or_else(|| {
                EmumbleError::validation(format!(
                    "server endpoint must be in 'host:port' format: {s:?}"
                ))
            })?;
            if host_part.contains(':') {
                return Err(EmumbleError::validation(format!(
                    "IPv6 server endpoint must be bracketed as '[ipv6]:port': {s:?}"
                )));
            }
            let port = parse_strict_port(port_str, s)?;
            Self::new(host_part, port)
        }
    }
}

impl AsRef<str> for ServerEndpointKey {
    fn as_ref(&self) -> &str {
        &self.host
    }
}

impl TryFrom<(String, u16)> for ServerEndpointKey {
    type Error = EmumbleError;

    fn try_from((host, port): (String, u16)) -> Result<Self> {
        Self::new(host, port)
    }
}

impl TryFrom<(&str, u16)> for ServerEndpointKey {
    type Error = EmumbleError;

    fn try_from((host, port): (&str, u16)) -> Result<Self> {
        Self::new(host, port)
    }
}
