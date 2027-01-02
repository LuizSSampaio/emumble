//! Atomic file persistence and optional read helpers.

#[cfg(test)]
mod tests;

use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use crate::error::{EmumbleError, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileSensitivity {
    Standard,
    Secret,
}

#[cfg(any(windows, test))]
const PERSIST_RETRY_DELAYS_MS: [u64; 7] = [0, 1, 2, 4, 8, 16, 32];
#[cfg(any(windows, test))]
const ERROR_SHARING_VIOLATION: i32 = 32;
#[cfg(any(windows, test))]
const ERROR_LOCK_VIOLATION: i32 = 33;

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

/// Atomically writes `bytes` to `path` via a sibling temporary file in the same
/// directory, calling `flush` and `sync_all` before renaming into place.
///
/// On Unix, when `sensitivity` is [`FileSensitivity::Secret`], newly created parent
/// directories use mode `0o700` and the sibling temporary file is explicitly set to
/// mode `0o600` before any secret bytes are written. Pre-existing parent directories
/// are not chmodded so shared ancestors keep their original permissions.
pub fn write_atomic(path: &Path, bytes: &[u8], sensitivity: FileSensitivity) -> Result<()> {
    if path.as_os_str().is_empty() || path.file_name().is_none() {
        return Err(EmumbleError::storage_io(
            path,
            io::Error::new(io::ErrorKind::InvalidInput, "target path must name a file"),
        ));
    }

    let parent = normalize_parent_dir(path);
    ensure_parent_dir(parent, sensitivity)?;

    let mut tmp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|err| EmumbleError::storage_io(path, err))?;

    #[cfg(unix)]
    if sensitivity == FileSensitivity::Secret {
        use std::os::unix::fs::PermissionsExt;

        tmp.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|err| EmumbleError::storage_io(path, err))?;
    }

    tmp.write_all(bytes)
        .map_err(|err| EmumbleError::storage_io(path, err))?;
    tmp.flush()
        .map_err(|err| EmumbleError::storage_io(path, err))?;
    tmp.as_file()
        .sync_all()
        .map_err(|err| EmumbleError::storage_io(path, err))?;

    persist_temp_file(tmp, path)
}

pub(crate) fn normalize_parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn ensure_parent_dir(parent: &Path, _sensitivity: FileSensitivity) -> Result<()> {
    #[cfg(unix)]
    if _sensitivity == FileSensitivity::Secret {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

        let existed = std::fs::symlink_metadata(parent).is_ok();
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .map_err(|err| EmumbleError::storage_io(parent, err))?;
        if !existed {
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
                .map_err(|err| EmumbleError::storage_io(parent, err))?;
        }
        return Ok(());
    }

    std::fs::create_dir_all(parent).map_err(|err| EmumbleError::storage_io(parent, err))
}

#[cfg(any(windows, test))]
fn is_retryable_windows_persist_error(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied
        || matches!(
            err.raw_os_error(),
            Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
        )
}

fn retry_persist<T>(
    mut tmp: T,
    delays_ms: &[u64],
    mut attempt: impl FnMut(T) -> std::result::Result<(), (io::Error, T)>,
    is_retryable: impl Fn(&io::Error) -> bool,
    mut sleep: impl FnMut(Duration),
) -> std::result::Result<(), (io::Error, T)> {
    let mut delay_iter = delays_ms.iter().copied();
    loop {
        match attempt(tmp) {
            Ok(()) => return Ok(()),
            Err((err, file)) => {
                if is_retryable(&err)
                    && let Some(delay_ms) = delay_iter.next()
                {
                    sleep(Duration::from_millis(delay_ms));
                    tmp = file;
                    continue;
                }
                return Err((err, file));
            }
        }
    }
}

#[cfg(windows)]
fn retry_schedule() -> &'static [u64] {
    &PERSIST_RETRY_DELAYS_MS
}

#[cfg(not(windows))]
fn retry_schedule() -> &'static [u64] {
    &[]
}

#[cfg(windows)]
fn is_retryable_persist_error(err: &io::Error) -> bool {
    is_retryable_windows_persist_error(err)
}

#[cfg(not(windows))]
fn is_retryable_persist_error(_: &io::Error) -> bool {
    false
}

#[cfg(windows)]
fn sleep_before_retry(duration: Duration) {
    if duration.is_zero() {
        std::thread::yield_now();
    } else {
        std::thread::sleep(duration);
    }
}

#[cfg(not(windows))]
fn sleep_before_retry(_: Duration) {}

fn persist_temp_file(tmp: tempfile::NamedTempFile, path: &Path) -> Result<()> {
    let result = retry_persist(
        tmp,
        retry_schedule(),
        |file| match file.persist(path) {
            Ok(_persisted) => Ok(()),
            Err(persist_err) => Err((persist_err.error, persist_err.file)),
        },
        is_retryable_persist_error,
        sleep_before_retry,
    );

    match result {
        Ok(()) => Ok(()),
        Err((err, file)) => {
            drop(file);
            Err(EmumbleError::storage_io(path, err))
        }
    }
}
