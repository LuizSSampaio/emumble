//! Shared pure-`std` utility primitives reused across workspace crates.

use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::{EmumbleError, Result};

/// Locks a [`Mutex`], recovering the inner guard if a previous holder panicked.
#[inline]
pub fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}

/// Returns the current UTC Unix timestamp in whole seconds.
pub fn current_unix_timestamp() -> i64 {
    let now = SystemTime::now();
    match now.duration_since(UNIX_EPOCH) {
        Ok(dur) => i64::try_from(dur.as_secs()).unwrap_or(i64::MAX),
        Err(err) => {
            let secs = i64::try_from(err.duration().as_secs()).unwrap_or(i64::MAX);
            secs.saturating_neg()
        }
    }
}

/// Replaces non-finite PCM samples (`NaN`, `±inf`) with `0.0`.
#[inline]
pub fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}

/// Replaces non-finite PCM samples with `0.0` and clamps finite samples to `[-1.0, 1.0]`.
#[inline]
pub fn sanitize_clamped(sample: f32) -> f32 {
    sanitize_sample(sample).clamp(-1.0, 1.0)
}

/// Trims `value`, rejecting empty strings or ASCII/Unicode control characters.
pub fn validate_non_empty_id(field: &str, value: &str) -> Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(EmumbleError::validation(format!(
            "{field} must not be empty"
        )));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(EmumbleError::validation(format!(
            "{field} must not contain control characters"
        )));
    }
    Ok(trimmed.to_owned())
}

/// Validates that `gain` is finite and within `[min, max]`, normalizing `-0.0` to `0.0`.
pub fn validate_gain(field: &str, gain: f32, min: f32, max: f32) -> Result<f32> {
    if !gain.is_finite() {
        return Err(EmumbleError::validation(format!("{field} must be finite")));
    }
    if !(min..=max).contains(&gain) {
        return Err(EmumbleError::validation(format!(
            "{field} {gain} out of allowed range {min}..={max}"
        )));
    }
    Ok(if gain == 0.0 { 0.0 } else { gain })
}

/// Transparent wrapper whose [`fmt::Debug`] output is always `"[REDACTED]"`.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Redacted<T>(pub T);

impl<T> Redacted<T> {
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl<T> Deref for Redacted<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> DerefMut for Redacted<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl<T> From<T> for Redacted<T> {
    fn from(value: T) -> Self {
        Self(value)
    }
}

/// Formats a secret collection in `Debug` output as `[]` or `[REDACTED; count=N]`.
pub(crate) struct RedactedCount(pub usize);

impl fmt::Debug for RedactedCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 == 0 {
            f.write_str("[]")
        } else {
            write!(f, "[REDACTED; count={}]", self.0)
        }
    }
}

/// Maps `Option<T>` to `Option<&'static str>` with `Some("[REDACTED]")` for `Debug`.
#[inline]
pub(crate) fn fmt_redacted_opt<T>(opt: &Option<T>) -> Option<&'static str> {
    opt.as_ref().map(|_| "[REDACTED]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn util_primitives_behave_as_expected() {
        let m = Mutex::new(41_u32);
        *lock_unpoisoned(&m) += 1;
        assert_eq!(*lock_unpoisoned(&m), 42);

        assert!(current_unix_timestamp() > 1_700_000_000);

        assert_eq!(sanitize_sample(f32::NAN), 0.0);
        assert_eq!(sanitize_sample(f32::INFINITY), 0.0);
        assert_eq!(sanitize_sample(1.5), 1.5);
        assert_eq!(sanitize_clamped(1.5), 1.0);
        assert_eq!(sanitize_clamped(-2.0), -1.0);

        assert_eq!(validate_non_empty_id("id", "  abc  ").unwrap(), "abc");
        assert!(validate_non_empty_id("id", "   ").is_err());
        assert!(validate_non_empty_id("id", "a\nb").is_err());

        let zero = validate_gain("gain", -0.0, 0.0, 2.0).unwrap();
        assert!(zero.is_sign_positive());
        assert!(validate_gain("gain", f32::NAN, 0.0, 2.0).is_err());
        assert!(validate_gain("gain", 2.5, 0.0, 2.0).is_err());

        let secret = Redacted("top-secret".to_owned());
        assert_eq!(format!("{secret:?}"), "[REDACTED]");
        assert_eq!(secret.as_str(), "top-secret");
        let json = serde_json::to_string(&secret).unwrap();
        assert_eq!(json, "\"top-secret\"");
        assert_eq!(
            serde_json::from_str::<Redacted<String>>(&json).unwrap(),
            secret
        );

        assert_eq!(format!("{:?}", RedactedCount(0)), "[]");
        assert_eq!(format!("{:?}", RedactedCount(3)), "[REDACTED; count=3]");
        assert_eq!(fmt_redacted_opt(&Some("pw")), Some("[REDACTED]"));
        assert_eq!(fmt_redacted_opt::<&str>(&None), None);
    }
}
