//! Shared validation helpers for persisted configuration fields.

use crate::error::{EmumbleError, Result};

/// Rejects strings containing any Unicode control character.
pub(crate) fn reject_control_chars(field: &str, value: &str) -> Result<()> {
    if value.chars().any(char::is_control) {
        return Err(EmumbleError::validation(format!(
            "{field} cannot contain control characters"
        )));
    }
    Ok(())
}

/// Validates an optional text field that must be non-blank and free of control characters.
pub(crate) fn validate_optional_control_free_text(field: &str, value: Option<&str>) -> Result<()> {
    if let Some(s) = value {
        reject_control_chars(field, s)?;
        if s.trim().is_empty() {
            return Err(EmumbleError::validation(format!(
                "{field} cannot be empty or whitespace-only when set"
            )));
        }
    }
    Ok(())
}

/// Validates a required text field that must be non-blank and free of control characters,
/// returning the trimmed value.
pub(crate) fn validate_required_control_free_text(field: &str, value: &str) -> Result<String> {
    reject_control_chars(field, value)?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(EmumbleError::validation(format!("{field} cannot be empty")));
    }
    Ok(trimmed.to_owned())
}

/// Strips an ASCII case-insensitive prefix from `input`.
pub(crate) fn strip_ascii_prefix<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &input[prefix.len()..])
}

/// Validates a `stun:`/`stuns:` or `turn:`/`turns:` ICE server URL.
pub(crate) fn validate_ice_url(
    kind: &str,
    raw: &str,
    plain_scheme: &str,
    secure_scheme: &str,
) -> Result<()> {
    if raw.is_empty() || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(EmumbleError::validation(format!(
            "{kind} server URL must be non-empty and contain no whitespace or control characters"
        )));
    }
    let rest = strip_ascii_prefix(raw, secure_scheme)
        .or_else(|| strip_ascii_prefix(raw, plain_scheme))
        .ok_or_else(|| {
            EmumbleError::validation(format!(
                "{kind} server URL must use '{plain_scheme}' or '{secure_scheme}' scheme: {raw:?}"
            ))
        })?;
    let target = rest.split('?').next().unwrap_or(rest);
    if target.is_empty() || target.starts_with(':') {
        return Err(EmumbleError::validation(format!(
            "{kind} server URL must include a host: {raw:?}"
        )));
    }
    Ok(())
}

/// Validates a decimal port in `1..=65535` with no sign or extra characters.
pub(crate) fn validate_strict_nonzero_port(context: &str, port_str: &str) -> Result<u16> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(EmumbleError::validation(format!(
            "{context} port must be a decimal integer in 1..=65535: {port_str:?}"
        )));
    }
    let port: u16 = port_str.parse().map_err(|_| {
        EmumbleError::validation(format!("{context} port overflows 1..=65535: {port_str:?}"))
    })?;
    if port == 0 {
        return Err(EmumbleError::validation(format!(
            "{context} port must be greater than 0"
        )));
    }
    Ok(port)
}
