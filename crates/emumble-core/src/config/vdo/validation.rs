use super::types::{MAX_CUSTOM_BITRATE_KBPS, MIN_CUSTOM_BITRATE_KBPS};
use crate::error::{EmumbleError, Result};

pub(super) fn validate_bitrate_kbps(kbps: u32) -> Result<()> {
    if !(MIN_CUSTOM_BITRATE_KBPS..=MAX_CUSTOM_BITRATE_KBPS).contains(&kbps) {
        return Err(EmumbleError::validation(format!(
            "custom video bitrate must be in {MIN_CUSTOM_BITRATE_KBPS}..={MAX_CUSTOM_BITRATE_KBPS} kbps, got {kbps}"
        )));
    }
    Ok(())
}

fn strip_ascii_prefix<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &input[prefix.len()..])
}

pub(super) fn validate_signaling_url(raw: &str) -> Result<()> {
    if raw.is_empty() || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(EmumbleError::validation(
            "VDO signaling_url must be non-empty and contain no whitespace or control characters",
        ));
    }
    let rest = strip_ascii_prefix(raw, "wss://")
        .or_else(|| strip_ascii_prefix(raw, "ws://"))
        .ok_or_else(|| {
            EmumbleError::validation(format!(
                "VDO signaling_url must use 'wss://' or 'ws://' scheme: {raw:?}"
            ))
        })?;
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.starts_with(':') {
        return Err(EmumbleError::validation(format!(
            "VDO signaling_url must include a host: {raw:?}"
        )));
    }
    Ok(())
}

pub(super) fn validate_stun_url(raw: &str) -> Result<()> {
    if raw.is_empty() || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(EmumbleError::validation(
            "STUN server URL must be non-empty and contain no whitespace or control characters",
        ));
    }
    let rest = strip_ascii_prefix(raw, "stuns:")
        .or_else(|| strip_ascii_prefix(raw, "stun:"))
        .ok_or_else(|| {
            EmumbleError::validation(format!(
                "STUN server URL must use 'stun:' or 'stuns:' scheme: {raw:?}"
            ))
        })?;
    let target = rest.split('?').next().unwrap_or(rest);
    if target.is_empty() || target.starts_with(':') {
        return Err(EmumbleError::validation(format!(
            "STUN server URL must include a host: {raw:?}"
        )));
    }
    Ok(())
}

pub(super) fn validate_turn_url(raw: &str) -> Result<()> {
    if raw.is_empty() || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(EmumbleError::validation(
            "TURN server URL must be non-empty and contain no whitespace or control characters",
        ));
    }
    let rest = strip_ascii_prefix(raw, "turns:")
        .or_else(|| strip_ascii_prefix(raw, "turn:"))
        .ok_or_else(|| {
            EmumbleError::validation(format!(
                "TURN server URL must use 'turn:' or 'turns:' scheme: {raw:?}"
            ))
        })?;
    let target = rest.split('?').next().unwrap_or(rest);
    if target.is_empty() || target.starts_with(':') {
        return Err(EmumbleError::validation(format!(
            "TURN server URL must include a host: {raw:?}"
        )));
    }
    Ok(())
}
