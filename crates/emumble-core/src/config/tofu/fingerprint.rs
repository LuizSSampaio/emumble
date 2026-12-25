use crate::error::{EmumbleError, Result};
use crate::ids::ServerEndpointKey;

const SHA256_HEX_LEN: usize = 64;
const SHA1_HEX_LEN: usize = 40;

/// Normalizes a SHA-256 fingerprint to 64 lowercase ASCII hexadecimal characters.
///
/// Accepts raw lowercase/uppercase hex, byte-pair colon-separated hex (`AA:BB:...`),
/// and ASCII whitespace separators; rejects malformed colons, odd groups, non-hex
/// characters, `-`, `.`, `0x`, non-ASCII whitespace, and wrong lengths.
pub fn normalize_sha256_hex(raw: &str) -> Result<String> {
    normalize_hex_fingerprint(raw, SHA256_HEX_LEN, "SHA-256")
}

/// Normalizes a SHA-1 fingerprint to 40 lowercase ASCII hexadecimal characters.
///
/// Accepts raw lowercase/uppercase hex, byte-pair colon-separated hex (`AA:BB:...`),
/// and ASCII whitespace separators; rejects malformed colons, odd groups, non-hex
/// characters, `-`, `.`, `0x`, non-ASCII whitespace, and wrong lengths.
pub fn normalize_sha1_hex(raw: &str) -> Result<String> {
    normalize_hex_fingerprint(raw, SHA1_HEX_LEN, "SHA-1")
}

fn normalize_hex_fingerprint(
    raw: &str,
    expected_hex_len: usize,
    algo_name: &str,
) -> Result<String> {
    let trimmed = raw.trim_matches(|c: char| c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return Err(EmumbleError::validation(format!(
            "{algo_name} fingerprint cannot be empty"
        )));
    }

    let mut out = String::with_capacity(expected_hex_len);
    let mut seen_hex = false;
    let mut prev_was_colon = false;
    let mut group_hex_len = 0usize;

    for ch in trimmed.chars() {
        if ch.is_ascii_hexdigit() {
            out.push(ch.to_ascii_lowercase());
            seen_hex = true;
            prev_was_colon = false;
            group_hex_len += 1;
        } else if ch == ':' {
            if !seen_hex || prev_was_colon || group_hex_len == 0 || !group_hex_len.is_multiple_of(2)
            {
                return Err(EmumbleError::validation(format!(
                    "malformed colon placement in {algo_name} fingerprint"
                )));
            }
            group_hex_len = 0;
            prev_was_colon = true;
        } else if ch.is_ascii_whitespace() {
            // Preserve `prev_was_colon` so sequences like `: :` are rejected.
        } else {
            return Err(EmumbleError::validation(format!(
                "invalid character {ch:?} in {algo_name} fingerprint"
            )));
        }
    }

    if prev_was_colon {
        return Err(EmumbleError::validation(format!(
            "{algo_name} fingerprint cannot end with ':'"
        )));
    }
    if out.len() != expected_hex_len {
        return Err(EmumbleError::validation(format!(
            "{algo_name} fingerprint must contain exactly {expected_hex_len} hex digits, got {}",
            out.len()
        )));
    }

    Ok(out)
}

pub(super) fn canonical_endpoint(endpoint: &ServerEndpointKey) -> Result<ServerEndpointKey> {
    ServerEndpointKey::new(&endpoint.host, endpoint.port)
}
