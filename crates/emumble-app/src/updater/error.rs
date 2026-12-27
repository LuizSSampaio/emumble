use std::error::Error;
use std::fmt;

/// Errors produced while checking for, downloading, or installing an update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    Http(String),
    InvalidResponse(String),
    Parse(String),
    UnsupportedPlatform(String),
    NoAsset(String),
    Io(String),
    Checksum(String),
    Version(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(msg) => write!(f, "update request failed: {msg}"),
            Self::InvalidResponse(msg) => write!(f, "invalid update response: {msg}"),
            Self::Parse(msg) => write!(f, "invalid release metadata: {msg}"),
            Self::UnsupportedPlatform(msg) => write!(f, "automatic updates are unavailable: {msg}"),
            Self::NoAsset(msg) => write!(f, "no compatible release asset found: {msg}"),
            Self::Io(msg) => write!(f, "failed to install update: {msg}"),
            Self::Checksum(msg) => write!(f, "update checksum verification failed: {msg}"),
            Self::Version(msg) => write!(f, "invalid version: {msg}"),
        }
    }
}

impl Error for UpdateError {}
