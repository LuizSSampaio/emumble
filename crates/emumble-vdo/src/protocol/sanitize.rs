use std::fmt;

use emumble_core::error::EmumbleError;

/// Default VDO.ninja encryption password when no explicit password is provided.
pub const DEFAULT_PASSWORD: &str = "someEncryptionKey123";
/// Default VDO.ninja hash and key-derivation salt.
pub const DEFAULT_SALT: &str = "vdo.ninja";
/// Default hex length for hashed stream suffixes.
pub const STREAM_HASH_LENGTH: usize = 6;
/// Default hex length for hashed room identifiers.
pub const ROOM_HASH_LENGTH: usize = 16;
/// Maximum byte length of a sanitized VDO.ninja stream identifier.
pub const MAX_SANITIZED_STREAM_ID_LEN: usize = 64;
/// Maximum byte length of a sanitized VDO.ninja room identifier.
pub const MAX_SANITIZED_ROOM_LEN: usize = 30;
/// Maximum character length of a sanitized VDO.ninja display label.
pub const MAX_SANITIZED_LABEL_LEN: usize = 100;

/// Explicit password handling mode for VDO.ninja signaling and media encryption.
#[derive(Clone, Default, PartialEq, Eq)]
pub enum PasswordMode {
    /// Use [`DEFAULT_PASSWORD`] (`"someEncryptionKey123"`).
    #[default]
    Default,
    /// Disable encryption and hashing (`password=false`).
    Disabled,
    /// Use an explicit user-supplied password (including literal `"false"`, `"0"`, `"off"`).
    Custom(String),
}

impl fmt::Debug for PasswordMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("PasswordMode::Default"),
            Self::Disabled => f.write_str("PasswordMode::Disabled"),
            Self::Custom(_) => f.write_str("PasswordMode::Custom([REDACTED])"),
        }
    }
}

impl PasswordMode {
    /// Resolves password mode from optional password text and `no_password` flag.
    ///
    /// Rejects contradictory `no_password = true` with `password = Some(_)`.
    pub fn from_parts(password: Option<&str>, no_password: bool) -> Result<Self, EmumbleError> {
        if no_password {
            if password.is_some() {
                return Err(EmumbleError::validation(
                    "cannot specify a password when no_password is true",
                ));
            }
            return Ok(Self::Disabled);
        }
        match password {
            Some(raw) if !raw.trim().is_empty() => Ok(Self::Custom(raw.to_owned())),
            _ => Ok(Self::Default),
        }
    }

    /// Returns `true` when signaling payloads and identifiers should be encrypted/hashed.
    pub fn is_encrypted(&self) -> bool {
        !matches!(self, Self::Disabled)
    }

    /// Returns the sanitized password string used for hashing and AES key derivation,
    /// or `None` when encryption is disabled.
    pub fn effective_sanitized_password(&self) -> Option<String> {
        match self {
            Self::Default => Some(DEFAULT_PASSWORD.to_owned()),
            Self::Disabled => None,
            Self::Custom(raw) => {
                let sanitized = sanitize_password(raw);
                if sanitized.is_empty() {
                    Some(DEFAULT_PASSWORD.to_owned())
                } else {
                    Some(sanitized)
                }
            }
        }
    }
}

/// Returns `DEFAULT_SALT` when `salt` is empty/whitespace, otherwise returns `salt`.
pub fn effective_salt(salt: &str) -> &str {
    if salt.trim().is_empty() {
        DEFAULT_SALT
    } else {
        salt
    }
}

fn sanitize_identifier(raw: &str, max_len: usize) -> String {
    let trimmed = raw.trim();
    let mut out = String::with_capacity(trimmed.len().min(max_len));
    let mut last_was_underscore = false;

    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
            last_was_underscore = false;
        } else if !last_was_underscore {
            out.push('_');
            last_was_underscore = true;
        }
        if out.len() >= max_len {
            break;
        }
    }
    out.truncate(max_len);
    out
}

fn random_stream_id_12() -> String {
    const ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut bytes = [0u8; 12];
    if aws_lc_rs::rand::fill(&mut bytes).is_err() {
        return "emumble00001".to_owned();
    }
    bytes
        .into_iter()
        .map(|b| ALPHABET[(b as usize) % ALPHABET.len()] as char)
        .collect()
}

/// Sanitizes a VDO.ninja stream ID: trims, collapses non-`[A-Za-z0-9_]` runs to `_`,
/// truncates to 64 bytes, and generates a random 12-char `[0-9a-z]` ID if empty.
pub fn sanitize_stream_id(raw: &str) -> String {
    let sanitized = sanitize_identifier(raw, MAX_SANITIZED_STREAM_ID_LEN);
    if sanitized.is_empty() {
        random_stream_id_12()
    } else {
        sanitized
    }
}

/// Sanitizes a VDO.ninja room name: trims, collapses non-`[A-Za-z0-9_]` runs to `_`,
/// and truncates to 30 bytes (empty stays `""`).
pub fn sanitize_room(raw: &str) -> String {
    sanitize_identifier(raw, MAX_SANITIZED_ROOM_LEN)
}

/// Percent-encodes UTF-8 bytes matching JavaScript `encodeURIComponent`.
///
/// Leaves ASCII alphanumerics and `- _ . ! ~ * ' ( )` unencoded.
pub fn encode_uri_component(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &byte in s.as_bytes() {
        let is_unreserved = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if is_unreserved {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0F) as usize] as char);
        }
    }
    out
}

/// Trims and percent-encodes a VDO.ninja password via [`encode_uri_component`].
pub fn sanitize_password(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        encode_uri_component(trimmed)
    }
}

/// Strips `\r` and `\n`, truncates to 100 chars, and trims surrounding whitespace.
pub fn sanitize_label(raw: &str) -> String {
    let cleaned: String = raw.chars().filter(|&ch| ch != '\r' && ch != '\n').collect();
    let trimmed = cleaned.trim();
    let capped: String = trimmed.chars().take(MAX_SANITIZED_LABEL_LEN).collect();
    capped.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_sanitizers_and_password_mode() {
        assert!(PasswordMode::from_parts(Some("secret"), true).is_err());
        assert!(format!("{:?}", PasswordMode::Custom("secret123".into())).contains("[REDACTED]"));

        for (raw, exp) in [
            ("mystream", "mystream"),
            ("my-stream", "my_stream"),
            ("my stream!", "my_stream_"),
            ("  padded ", "padded"),
            ("über-cam", "_ber_cam"),
            ("cam.1/2", "cam_1_2"),
            ("___", "___"),
        ] {
            assert_eq!(sanitize_stream_id(raw), exp);
        }
        assert_eq!(sanitize_stream_id(&"a".repeat(70)).len(), 64);
        assert_eq!(sanitize_stream_id("   ").len(), 12);

        for (raw, exp) in [
            ("myroom", "myroom"),
            ("my-room", "my_room"),
            ("Room 42", "Room_42"),
            (" spaced ", "spaced"),
            ("room/with/slashes", "room_with_slashes"),
        ] {
            assert_eq!(sanitize_room(raw), exp);
        }
        assert_eq!(sanitize_room(&"r".repeat(40)).len(), 30);
        assert_eq!(sanitize_room("   "), "");

        for (raw, exp) in [
            ("simple", "simple"),
            ("p w%&é", "p%20w%25%26%C3%A9"),
            (" trimmed ", "trimmed"),
            ("!'()*-._~", "!'()*-._~"),
            ("a+b=c&d", "a%2Bb%3Dc%26d"),
            (
                "ünïcödé 日本",
                "%C3%BCn%C3%AFc%C3%B6d%C3%A9%20%E6%97%A5%E6%9C%AC",
            ),
            ("%20literal", "%2520literal"),
        ] {
            assert_eq!(sanitize_password(raw), exp);
        }
        assert_eq!(sanitize_label("  spaced  "), "spaced");
        assert_eq!(sanitize_label("multi\nline"), "multiline");
        assert_eq!(sanitize_label(&"x".repeat(120)).len(), 100);
    }
}
