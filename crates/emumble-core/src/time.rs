//! Shared wall-clock time helpers.

/// Returns the current UTC Unix timestamp in whole seconds.
pub fn current_unix_timestamp() -> i64 {
    ::time::OffsetDateTime::now_utc().unix_timestamp()
}
