use std::io;
use std::time::Duration;

use super::super::retry::{
    ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, PERSIST_RETRY_DELAYS_MS,
    is_retryable_windows_persist_error, retry_persist,
};

#[test]
fn retry_persist_state_machine_transient_and_fatal() {
    assert!(is_retryable_windows_persist_error(&io::Error::new(
        io::ErrorKind::PermissionDenied,
        "denied"
    )));
    assert!(is_retryable_windows_persist_error(
        &io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION)
    ));
    assert!(is_retryable_windows_persist_error(
        &io::Error::from_raw_os_error(ERROR_LOCK_VIOLATION)
    ));
    assert!(!is_retryable_windows_persist_error(&io::Error::new(
        io::ErrorKind::InvalidInput,
        "bad input"
    )));

    // Transient errors succeed on 3rd attempt while preserving file handle ownership.
    let mut attempts = 0usize;
    let mut sleeps = Vec::new();
    let ok = retry_persist(
        "temp-handle",
        &PERSIST_RETRY_DELAYS_MS,
        |handle| {
            assert_eq!(handle, "temp-handle");
            attempts += 1;
            match attempts {
                1 => Err((
                    io::Error::new(io::ErrorKind::PermissionDenied, "busy"),
                    handle,
                )),
                2 => Err((
                    io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION),
                    handle,
                )),
                _ => Ok(()),
            }
        },
        is_retryable_windows_persist_error,
        |d| sleeps.push(d),
    );
    assert!(ok.is_ok());
    assert_eq!(attempts, 3);
    assert_eq!(
        sleeps,
        vec![Duration::from_millis(0), Duration::from_millis(1)]
    );

    // Exhaustion executes delays.len() + 1 attempts and returns final error + handle.
    let mut exhaust_attempts = 0usize;
    let mut exhaust_sleeps = Vec::new();
    let exhausted = retry_persist(
        "temp-exhaust",
        &PERSIST_RETRY_DELAYS_MS,
        |handle| {
            exhaust_attempts += 1;
            Err((io::Error::from_raw_os_error(ERROR_LOCK_VIOLATION), handle))
        },
        is_retryable_windows_persist_error,
        |d| exhaust_sleeps.push(d),
    );
    let (err, returned_handle) = exhausted.expect_err("must exhaust retries");
    assert_eq!(returned_handle, "temp-exhaust");
    assert_eq!(err.raw_os_error(), Some(ERROR_LOCK_VIOLATION));
    assert_eq!(exhaust_attempts, PERSIST_RETRY_DELAYS_MS.len() + 1);
    assert_eq!(
        exhaust_sleeps,
        PERSIST_RETRY_DELAYS_MS
            .iter()
            .map(|&ms| Duration::from_millis(ms))
            .collect::<Vec<_>>()
    );

    // Non-retryable error stops immediately with zero sleeps.
    let mut fatal_attempts = 0usize;
    let mut fatal_sleeps = 0usize;
    let fatal = retry_persist(
        "temp-fatal",
        &PERSIST_RETRY_DELAYS_MS,
        |handle| {
            fatal_attempts += 1;
            Err((
                io::Error::new(io::ErrorKind::InvalidInput, "invalid"),
                handle,
            ))
        },
        is_retryable_windows_persist_error,
        |_| fatal_sleeps += 1,
    );
    let (fatal_err, fatal_handle) = fatal.expect_err("fatal error must return immediately");
    assert_eq!(fatal_handle, "temp-fatal");
    assert_eq!(fatal_err.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(fatal_attempts, 1);
    assert_eq!(fatal_sleeps, 0);
}
