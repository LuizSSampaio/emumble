use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::TargetPlatform;
use crate::error::{EmumbleError, Result};

const MAX_IDENTITY_EXT_LEN: usize = 16;

fn is_non_empty_clean_env_path(raw: &OsStr) -> bool {
    if raw.is_empty() {
        return false;
    }
    let bytes = raw.as_encoded_bytes();
    if bytes.contains(&0) {
        return false;
    }
    if let Some(s) = raw.to_str() {
        !s.trim().is_empty() && !s.chars().any(char::is_control)
    } else {
        !bytes.iter().all(u8::is_ascii_whitespace) && !bytes.iter().any(|&b| b < 0x20 || b == 0x7f)
    }
}

fn is_non_blank_component(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => !s.trim().is_empty(),
        Err(_) => !bytes.iter().all(u8::is_ascii_whitespace),
    }
}

fn is_linux_absolute(raw: &OsStr) -> bool {
    is_non_empty_clean_env_path(raw) && raw.as_encoded_bytes().starts_with(b"/")
}

fn is_windows_absolute(raw: &OsStr) -> bool {
    if !is_non_empty_clean_env_path(raw) {
        return false;
    }
    let bytes = raw.as_encoded_bytes();

    // Drive-letter rooted path, e.g. `C:\...` or `c:/...`.
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }

    // Backslash UNC or Windows device path, e.g. `\\server\share` or `\\?\C:\...`.
    if let Some(rest) = bytes.strip_prefix(b"\\\\")
        && let Some(sep_idx) = rest.iter().position(|&b| b == b'\\' || b == b'/')
    {
        let server = &rest[..sep_idx];
        let after_server = &rest[sep_idx + 1..];
        let share_end = after_server
            .iter()
            .position(|&b| b == b'\\' || b == b'/')
            .unwrap_or(after_server.len());
        let share = &after_server[..share_end];
        return is_non_blank_component(server) && is_non_blank_component(share);
    }

    false
}

pub(super) fn env_path(
    env: &impl Fn(&str) -> Option<OsString>,
    key: &str,
    platform: TargetPlatform,
) -> Option<PathBuf> {
    let val = env(key)?;
    let valid = match platform {
        TargetPlatform::Linux => is_linux_absolute(&val),
        TargetPlatform::Windows => is_windows_absolute(&val),
    };
    valid.then(|| PathBuf::from(val))
}

pub(super) fn join_platform(platform: TargetPlatform, base: &Path, segment: &str) -> PathBuf {
    match platform {
        TargetPlatform::Linux => {
            let mut joined = base.as_os_str().to_os_string();
            let bytes = base.as_os_str().as_encoded_bytes();
            if !bytes.ends_with(b"/") {
                joined.push("/");
            }
            joined.push(segment);
            PathBuf::from(joined)
        }
        TargetPlatform::Windows => {
            let mut joined = base.as_os_str().to_os_string();
            let bytes = base.as_os_str().as_encoded_bytes();
            if !bytes.ends_with(b"\\") && !bytes.ends_with(b"/") {
                joined.push("\\");
            }
            joined.push(segment);
            PathBuf::from(joined)
        }
    }
}

pub(super) fn normalize_identity_ext(ext: &str) -> Result<String> {
    let normalized = ext.strip_prefix('.').unwrap_or(ext);
    if normalized.is_empty() {
        return Err(EmumbleError::validation(format!(
            "identity file extension cannot be empty: {ext:?}"
        )));
    }
    if normalized.len() > MAX_IDENTITY_EXT_LEN
        || !normalized.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(EmumbleError::validation(format!(
            "identity file extension must be 1..={MAX_IDENTITY_EXT_LEN} ASCII alphanumeric characters (with optional single leading '.'): {ext:?}"
        )));
    }
    Ok(normalized.to_ascii_lowercase())
}
