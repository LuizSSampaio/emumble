//! Shared validation helpers for optional persisted text fields.

use crate::error::{EmumbleError, Result};

/// Validates an optional text field that must be non-blank and free of control characters.
pub(crate) fn validate_optional_control_free_text(field: &str, value: Option<&str>) -> Result<()> {
    if let Some(s) = value {
        if s.chars().any(char::is_control) {
            return Err(EmumbleError::validation(format!(
                "{field} cannot contain control characters"
            )));
        }
        if s.trim().is_empty() {
            return Err(EmumbleError::validation(format!(
                "{field} cannot be empty or whitespace-only when set"
            )));
        }
    }
    Ok(())
}
