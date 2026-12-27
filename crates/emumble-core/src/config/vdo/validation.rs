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

fn validate_signaling_port(port_str: &str) -> Result<()> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(EmumbleError::validation(format!(
            "VDO signaling_url port must be a decimal integer in 1..=65535: {port_str:?}"
        )));
    }
    let port: u16 = port_str.parse().map_err(|_| {
        EmumbleError::validation(format!(
            "VDO signaling_url port overflows 1..=65535: {port_str:?}"
        ))
    })?;
    if port == 0 {
        return Err(EmumbleError::validation(
            "VDO signaling_url port must be greater than 0",
        ));
    }
    Ok(())
}

fn validate_hostname(host: &str) -> Result<()> {
    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return Err(EmumbleError::validation(format!(
            "VDO signaling_url contains invalid host: {host:?}"
        )));
    }
    Ok(())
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
    if authority.contains('@') {
        return Err(EmumbleError::validation(
            "VDO signaling_url must not contain embedded userinfo credentials",
        ));
    }
    if let Some(after_bracket) = authority.strip_prefix('[') {
        let (ip_str, suffix) = after_bracket.split_once(']').ok_or_else(|| {
            EmumbleError::validation(format!(
                "VDO signaling_url has unclosed IPv6 bracket: {raw:?}"
            ))
        })?;
        ip_str.parse::<std::net::Ipv6Addr>().map_err(|_| {
            EmumbleError::validation(format!(
                "VDO signaling_url contains invalid IPv6 host: {ip_str:?}"
            ))
        })?;
        if !suffix.is_empty() {
            let port_str = suffix.strip_prefix(':').ok_or_else(|| {
                EmumbleError::validation(format!(
                    "VDO signaling_url IPv6 authority suffix must be ':port': {raw:?}"
                ))
            })?;
            validate_signaling_port(port_str)?;
        }
    } else {
        if authority.contains('[') || authority.contains(']') {
            return Err(EmumbleError::validation(format!(
                "VDO signaling_url contains unexpected bracket character: {raw:?}"
            )));
        }
        let host = match authority.split_once(':') {
            Some((host, port_str)) => {
                if port_str.contains(':') {
                    return Err(EmumbleError::validation(format!(
                        "VDO signaling_url IPv6 literals must be enclosed in brackets: {raw:?}"
                    )));
                }
                validate_signaling_port(port_str)?;
                host
            }
            None => authority,
        };
        validate_hostname(host)?;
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
