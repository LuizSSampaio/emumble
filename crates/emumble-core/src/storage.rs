mod atomic;
mod retry;

#[cfg(test)]
mod tests;

pub use atomic::write_atomic;

use std::io;
use std::path::Path;

use crate::error::{EmumbleError, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileSensitivity {
    Standard,
    Secret,
}

/// Reads `path` as UTF-8 text, returning `Ok(None)` when the file does not exist.
pub fn read_optional_string(path: &Path) -> Result<Option<String>> {
    match read_optional_bytes(path)? {
        None => Ok(None),
        Some(bytes) => String::from_utf8(bytes).map(Some).map_err(|err| {
            EmumbleError::storage_io(path, io::Error::new(io::ErrorKind::InvalidData, err))
        }),
    }
}

/// Reads `path` as raw bytes, returning `Ok(None)` when the file does not exist.
pub fn read_optional_bytes(path: &Path) -> Result<Option<Vec<u8>>> {
    if path.as_os_str().is_empty() {
        return Err(EmumbleError::storage_io(
            path,
            io::Error::new(io::ErrorKind::InvalidInput, "path cannot be empty"),
        ));
    }

    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(EmumbleError::storage_io(path, err)),
    }
}
