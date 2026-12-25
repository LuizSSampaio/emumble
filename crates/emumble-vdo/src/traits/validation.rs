//! Validation helpers for VDO.ninja identifiers, labels, secrets, and URLs.

use std::net::Ipv6Addr;

use super::service::{MAX_LABEL_LEN, VdoError};

pub(super) fn validate_safe_token(kind: &str, raw: &str, max_len: usize) -> Result<(), VdoError> {
    if raw.is_empty() {
        return Err(VdoError::Validation(format!("{kind} must not be empty")));
    }
    if raw.len() > max_len {
        return Err(VdoError::Validation(format!(
            "{kind} length {} exceeds maximum {max_len}",
            raw.len()
        )));
    }
    if !raw
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(VdoError::Validation(format!(
            "{kind} must contain only ASCII alphanumeric characters, '_', or '-'"
        )));
    }
    Ok(())
}

pub(super) fn validate_label(raw: &str) -> Result<(), VdoError> {
    if raw.trim().is_empty() {
        return Err(VdoError::Validation("label must not be empty".to_owned()));
    }
    if raw.chars().any(char::is_control) {
        return Err(VdoError::Validation(
            "label must not contain control characters".to_owned(),
        ));
    }
    if raw.len() > MAX_LABEL_LEN {
        return Err(VdoError::Validation(format!(
            "label length {} exceeds maximum {MAX_LABEL_LEN}",
            raw.len()
        )));
    }
    Ok(())
}

pub(super) fn validate_optional_secret(kind: &str, value: Option<&str>) -> Result<(), VdoError> {
    if let Some(secret) = value {
        if secret.is_empty() {
            return Err(VdoError::Validation(format!(
                "{kind} must not be empty when provided"
            )));
        }
        if secret.chars().any(char::is_control) {
            return Err(VdoError::Validation(format!(
                "{kind} must not contain control characters"
            )));
        }
    }
    Ok(())
}

pub(super) fn validate_optional_non_empty(kind: &str, value: Option<&str>) -> Result<(), VdoError> {
    if let Some(text) = value {
        if text.trim().is_empty() {
            return Err(VdoError::Validation(format!(
                "{kind} must not be empty when provided"
            )));
        }
        if text.chars().any(char::is_control) {
            return Err(VdoError::Validation(format!(
                "{kind} must not contain control characters"
            )));
        }
    }
    Ok(())
}

fn validate_port(port_str: &str) -> Result<u16, VdoError> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(VdoError::Validation(format!(
            "signaling URL port '{port_str}' must be a decimal integer in 1..=65535"
        )));
    }
    let port: u16 = port_str.parse().map_err(|_| {
        VdoError::Validation(format!(
            "signaling URL port '{port_str}' overflows 1..=65535"
        ))
    })?;
    if port == 0 {
        return Err(VdoError::Validation(
            "signaling URL port must be > 0".to_owned(),
        ));
    }
    Ok(port)
}

pub(super) fn validate_signaling_url(raw: &str) -> Result<(), VdoError> {
    if raw.is_empty() || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(VdoError::Validation(
            "signaling URL must be non-empty and contain no whitespace or control characters"
                .to_owned(),
        ));
    }
    let (scheme, rest) = raw.split_once("://").ok_or_else(|| {
        VdoError::Validation("signaling URL must include a `ws://` or `wss://` scheme".to_owned())
    })?;
    if !scheme.eq_ignore_ascii_case("wss") && !scheme.eq_ignore_ascii_case("ws") {
        return Err(VdoError::Validation(format!(
            "signaling URL scheme '{scheme}' must be 'ws' or 'wss'"
        )));
    }

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return Err(VdoError::Validation(
            "signaling URL must include a host".to_owned(),
        ));
    }
    if authority.contains('@') {
        return Err(VdoError::Validation(
            "signaling URL must not contain embedded userinfo credentials".to_owned(),
        ));
    }

    if let Some(after_bracket) = authority.strip_prefix('[') {
        let (ip_str, suffix) = after_bracket.split_once(']').ok_or_else(|| {
            VdoError::Validation("signaling URL has unclosed IPv6 bracket".to_owned())
        })?;
        ip_str.parse::<Ipv6Addr>().map_err(|_| {
            VdoError::Validation(format!(
                "signaling URL contains invalid IPv6 host '{ip_str}'"
            ))
        })?;
        if !suffix.is_empty() {
            let port_str = suffix.strip_prefix(':').ok_or_else(|| {
                VdoError::Validation(
                    "signaling URL IPv6 authority suffix must be `:<port>`".to_owned(),
                )
            })?;
            let _ = validate_port(port_str)?;
        }
    } else {
        if authority.contains('[') || authority.contains(']') {
            return Err(VdoError::Validation(
                "signaling URL contains unexpected bracket character".to_owned(),
            ));
        }
        let host = match authority.split_once(':') {
            Some((h, port_str)) => {
                if port_str.contains(':') {
                    return Err(VdoError::Validation(
                        "signaling URL IPv6 literals must be enclosed in brackets".to_owned(),
                    ));
                }
                let _ = validate_port(port_str)?;
                h
            }
            None => authority,
        };
        if host.is_empty()
            || host.starts_with('.')
            || host.ends_with('.')
            || host.contains("..")
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        {
            return Err(VdoError::Validation(format!(
                "signaling URL contains invalid host '{host}'"
            )));
        }
    }

    Ok(())
}

pub(super) fn validate_ice_url(raw: &str) -> Result<(), VdoError> {
    if raw.is_empty() || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(VdoError::Validation(
            "ICE server URL must be non-empty and contain no whitespace or control characters"
                .to_owned(),
        ));
    }
    let (scheme, rest) = raw.split_once(':').ok_or_else(|| {
        VdoError::Validation("ICE server URL must include a scheme (`stun:`/`turn:`)".to_owned())
    })?;
    if !scheme.eq_ignore_ascii_case("stun")
        && !scheme.eq_ignore_ascii_case("stuns")
        && !scheme.eq_ignore_ascii_case("turn")
        && !scheme.eq_ignore_ascii_case("turns")
    {
        return Err(VdoError::Validation(format!(
            "ICE server URL scheme '{scheme}' must be stun, stuns, turn, or turns"
        )));
    }
    let target = rest.split_once('?').map_or(rest, |(t, _)| t);
    if target.trim().is_empty() {
        return Err(VdoError::Validation(
            "ICE server URL must include a server target".to_owned(),
        ));
    }
    Ok(())
}
