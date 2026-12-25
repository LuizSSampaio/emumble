use std::path::{Component, Path, PathBuf};

use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::error::{EmumbleError, Result};

/// Computes `(sha1_hex, sha256_hex)` lowercase digests for raw identity bytes.
///
/// Tuple order is `(SHA-1 40-hex, SHA-256 64-hex)`.
pub fn compute_fingerprints(data: &[u8]) -> (String, String) {
    let sha1_digest = Sha1::digest(data);
    let sha256_digest = Sha256::digest(data);
    (
        encode_lower_hex(&sha1_digest),
        encode_lower_hex(&sha256_digest),
    )
}

fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub(super) fn validate_label(raw: &str) -> Result<String> {
    if raw.chars().any(char::is_control) {
        return Err(EmumbleError::validation(
            "identity label cannot contain control characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(EmumbleError::validation("identity label cannot be empty"));
    }
    Ok(trimmed.to_owned())
}

/// Validates that `path` is a portable, strictly relative path without traversal,
/// drive letters, backslashes, alternate data streams, or control characters on
/// both Unix and Windows.
pub fn validate_identity_relative_path(path: &Path) -> Result<PathBuf> {
    let raw = path
        .to_str()
        .ok_or_else(|| EmumbleError::validation("identity relative path must be valid UTF-8"))?;
    if raw.is_empty() {
        return Err(EmumbleError::validation(
            "identity relative path cannot be empty",
        ));
    }
    if raw.chars().any(char::is_control) {
        return Err(EmumbleError::validation(
            "identity relative path cannot contain control characters",
        ));
    }
    if raw.contains('\\') {
        return Err(EmumbleError::validation(format!(
            "identity relative path cannot contain backslashes: {raw:?}"
        )));
    }
    if raw.contains(':') {
        return Err(EmumbleError::validation(format!(
            "identity relative path cannot contain ':': {raw:?}"
        )));
    }
    if raw.starts_with('/') {
        return Err(EmumbleError::validation(format!(
            "identity relative path must be relative: {raw:?}"
        )));
    }

    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => {
                return Err(EmumbleError::validation(format!(
                    "identity relative path contains disallowed component: {raw:?}"
                )));
            }
        }
    }

    for segment in raw.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(EmumbleError::validation(format!(
                "identity relative path contains disallowed segment {segment:?}: {raw:?}"
            )));
        }
        if segment.ends_with(' ') || segment.ends_with('.') {
            return Err(EmumbleError::validation(format!(
                "identity relative path segment cannot end with space or '.': {raw:?}"
            )));
        }
        if is_windows_reserved_device_name(segment) {
            return Err(EmumbleError::validation(format!(
                "identity relative path segment uses reserved Windows device name {segment:?}: {raw:?}"
            )));
        }
    }

    let portable = PathBuf::from(raw);
    if !portable.is_relative() {
        return Err(EmumbleError::validation(format!(
            "identity relative path must remain relative: {raw:?}"
        )));
    }
    Ok(portable)
}

fn is_windows_reserved_device_name(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub(super) fn path_collision_key(path: &Path) -> String {
    path.to_string_lossy().to_ascii_lowercase()
}
