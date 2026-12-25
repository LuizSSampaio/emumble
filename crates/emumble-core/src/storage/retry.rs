use std::io;
use std::path::Path;
use std::time::Duration;

use crate::error::{EmumbleError, Result};

pub(super) const PERSIST_RETRY_DELAYS_MS: [u64; 7] = [0, 1, 2, 4, 8, 16, 32];

#[cfg(any(windows, test))]
pub(super) const ERROR_SHARING_VIOLATION: i32 = 32;
#[cfg(any(windows, test))]
pub(super) const ERROR_LOCK_VIOLATION: i32 = 33;

#[cfg(any(windows, test))]
pub(super) fn is_retryable_windows_persist_error(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied
        || matches!(
            err.raw_os_error(),
            Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
        )
}

pub(super) fn retry_persist<T>(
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
pub(super) fn persist_temp_file(tmp: tempfile::NamedTempFile, path: &Path) -> Result<()> {
    let result = retry_persist(
        tmp,
        &PERSIST_RETRY_DELAYS_MS,
        |file| match file.persist(path) {
            Ok(_persisted) => Ok(()),
            Err(persist_err) => Err((persist_err.error, persist_err.file)),
        },
        is_retryable_windows_persist_error,
        |duration| {
            if duration.is_zero() {
                std::thread::yield_now();
            } else {
                std::thread::sleep(duration);
            }
        },
    );

    match result {
        Ok(()) => Ok(()),
        Err((err, file)) => {
            drop(file);
            Err(EmumbleError::storage_io(path, err))
        }
    }
}

#[cfg(not(windows))]
pub(super) fn persist_temp_file(tmp: tempfile::NamedTempFile, path: &Path) -> Result<()> {
    let _ = PERSIST_RETRY_DELAYS_MS;
    // Reuse retry_persist with zero retries so the helper remains wired on all targets.
    let result = retry_persist(
        tmp,
        &[],
        |file| match file.persist(path) {
            Ok(_persisted) => Ok(()),
            Err(persist_err) => Err((persist_err.error, persist_err.file)),
        },
        |_| false,
        |_| {},
    );

    match result {
        Ok(()) => Ok(()),
        Err((err, file)) => {
            drop(file);
            Err(EmumbleError::storage_io(path, err))
        }
    }
}
