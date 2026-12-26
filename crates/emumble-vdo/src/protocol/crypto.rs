use aws_lc_rs::cipher::{
    AES_256, DecryptionContext, EncryptionContext, PaddedBlockDecryptingKey,
    PaddedBlockEncryptingKey, UnboundCipherKey,
};
use aws_lc_rs::iv::FixedLength;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::sanitize::{PasswordMode, ROOM_HASH_LENGTH, STREAM_HASH_LENGTH, effective_salt};
use crate::traits::VdoError;

/// Computes lowercase hex SHA-256 of `input`, truncated to `(length / 2) * 2` chars (`0` => full 64).
pub fn generate_hash(input: &str, length: usize) -> String {
    let digest = Sha256::digest(input.as_bytes());
    let full = hex::encode(digest);
    if length == 0 {
        return full;
    }
    let hex_len = ((length / 2) * 2).min(full.len());
    full[..hex_len].to_owned()
}

/// Computes the 6-hex-character VDO.ninja stream hash suffix for `(sanitized_pw, salt)`.
pub fn stream_hash_suffix(sanitized_pw: &str, salt: &str) -> String {
    let salt = effective_salt(salt);
    generate_hash(&format!("{sanitized_pw}{salt}"), STREAM_HASH_LENGTH)
}

/// Appends the 6-char stream hash suffix to `stream_id`.
pub fn hash_stream_id(stream_id: &str, sanitized_pw: &str, salt: &str) -> String {
    let suffix = stream_hash_suffix(sanitized_pw, salt);
    format!("{stream_id}{suffix}")
}

/// Computes the 16-hex-character hashed room ID for `(room, sanitized_pw, salt)`.
pub fn hash_room(room: &str, sanitized_pw: &str, salt: &str) -> String {
    let salt = effective_salt(salt);
    generate_hash(&format!("{room}{sanitized_pw}{salt}"), ROOM_HASH_LENGTH)
}

/// Hashes `stream_id` according to `mode`, leaving it unchanged when `PasswordMode::Disabled`.
pub fn hash_stream_id_for_mode(stream_id: &str, mode: &PasswordMode, salt: &str) -> String {
    match mode.effective_sanitized_password() {
        Some(pw) => hash_stream_id(stream_id, &pw, salt),
        None => stream_id.to_owned(),
    }
}

/// Hashes `room` according to `mode`, leaving it unchanged when `PasswordMode::Disabled`.
pub fn hash_room_for_mode(room: &str, mode: &PasswordMode, salt: &str) -> String {
    match mode.effective_sanitized_password() {
        Some(pw) => hash_room(room, &pw, salt),
        None => room.to_owned(),
    }
}

/// Builds the browser-compatible UTF-16 low-byte array (`charCodeAt(i) & 0xff`) for AES key hashing.
pub fn browser_aes_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16().map(|unit| unit as u8).collect()
}

/// Derives the 32-byte AES-256 key from `phrase = "{sanitized_pw}{salt}"`.
pub fn key_for(phrase: &str) -> [u8; 32] {
    Sha256::digest(browser_aes_bytes(phrase)).into()
}

/// Builds the key-derivation phrase `"{sanitized_pw}{salt}"`.
pub fn key_phrase(sanitized_pw: &str, salt: &str) -> String {
    let salt = effective_salt(salt);
    format!("{sanitized_pw}{salt}")
}

/// Encrypts `plaintext` with AES-256-CBC (PKCS#7) using `phrase` and an explicit 16-byte `iv`.
///
/// Returns `(ciphertext_hex, iv_hex)`.
pub fn encrypt_with_iv(
    plaintext: &str,
    phrase: &str,
    iv: &[u8; 16],
) -> Result<(String, String), VdoError> {
    let key_bytes = key_for(phrase);
    let unbound = UnboundCipherKey::new(&AES_256, &key_bytes)
        .map_err(|_| VdoError::Validation("failed to initialize AES-256 key".to_owned()))?;
    let encrypting_key = PaddedBlockEncryptingKey::cbc_pkcs7(unbound).map_err(|_| {
        VdoError::Validation("failed to initialize AES-256-CBC encryptor".to_owned())
    })?;
    let mut in_out = browser_aes_bytes(plaintext);
    let ctx = EncryptionContext::Iv128(FixedLength::from(*iv));
    encrypting_key
        .less_safe_encrypt(&mut in_out, ctx)
        .map_err(|_| VdoError::Validation("AES-256-CBC encryption failed".to_owned()))?;
    Ok((hex::encode(&in_out), hex::encode(iv)))
}

/// Encrypts `plaintext` with AES-256-CBC (PKCS#7) using `phrase` and a random 16-byte IV.
///
/// Returns `(ciphertext_hex, iv_hex)`.
pub fn encrypt_message(plaintext: &str, phrase: &str) -> Result<(String, String), VdoError> {
    let mut iv = [0u8; 16];
    aws_lc_rs::rand::fill(&mut iv)
        .map_err(|_| VdoError::Validation("failed to generate random AES IV".to_owned()))?;
    encrypt_with_iv(plaintext, phrase, &iv)
}

/// Decrypts hex-encoded AES-256-CBC (PKCS#7) `ciphertext_hex` and `iv_hex` using `phrase`.
pub fn decrypt_message(
    ciphertext_hex: &str,
    iv_hex: &str,
    phrase: &str,
) -> Result<String, VdoError> {
    let mut buf = hex::decode(ciphertext_hex.trim())
        .map_err(|err| VdoError::Validation(format!("invalid ciphertext hex: {err}")))?;
    let iv_bytes = hex::decode(iv_hex.trim())
        .map_err(|err| VdoError::Validation(format!("invalid IV hex: {err}")))?;
    let iv_arr: [u8; 16] = iv_bytes
        .try_into()
        .map_err(|_| VdoError::Validation("AES-CBC IV must be exactly 16 bytes".to_owned()))?;

    let key_bytes = key_for(phrase);
    let unbound = UnboundCipherKey::new(&AES_256, &key_bytes)
        .map_err(|_| VdoError::Validation("failed to initialize AES-256 key".to_owned()))?;
    let decrypting_key = PaddedBlockDecryptingKey::cbc_pkcs7(unbound).map_err(|_| {
        VdoError::Validation("failed to initialize AES-256-CBC decryptor".to_owned())
    })?;
    let ctx = DecryptionContext::Iv128(FixedLength::from(iv_arr));
    let plaintext = decrypting_key
        .decrypt(&mut buf, ctx)
        .map_err(|_| VdoError::Validation("AES-256-CBC decryption failed".to_owned()))?;
    Ok(plaintext.iter().map(|&b| char::from(b)).collect())
}

/// Encrypts JSON `payload` when `mode` is encrypted, returning `(wire_value, optional_iv_hex)`.
pub fn encode_peer_payload(
    payload: &Value,
    mode: &PasswordMode,
    salt: &str,
) -> Result<(Value, Option<String>), VdoError> {
    match mode.effective_sanitized_password() {
        Some(pw) => {
            let phrase = key_phrase(&pw, salt);
            let plaintext = serde_json::to_string(payload).map_err(|err| {
                VdoError::Validation(format!("failed to encode peer payload: {err}"))
            })?;
            let (ct_hex, iv_hex) = encrypt_message(&plaintext, &phrase)?;
            Ok((Value::String(ct_hex), Some(iv_hex)))
        }
        None => Ok((payload.clone(), None)),
    }
}

/// Decrypts an inbound peer payload when `vector` is present, or returns plaintext JSON.
pub fn decode_peer_payload(
    value: &Value,
    vector: Option<&str>,
    mode: &PasswordMode,
    salt: &str,
) -> Result<Value, VdoError> {
    if let Some(iv_hex) = vector {
        let ct_hex = value.as_str().ok_or_else(|| {
            VdoError::Validation("encrypted peer payload must be a hex string".to_owned())
        })?;
        let pw = mode.effective_sanitized_password().ok_or_else(|| {
            VdoError::Validation("received encrypted payload while password is disabled".to_owned())
        })?;
        let plaintext = decrypt_message(ct_hex, iv_hex, &key_phrase(&pw, salt))?;
        return serde_json::from_str(&plaintext).map_err(|err| {
            VdoError::Validation(format!("decrypted peer payload is invalid JSON: {err}"))
        });
    }
    if let Some(raw) = value.as_str()
        && let Ok(parsed) = serde_json::from_str::<Value>(raw)
    {
        return Ok(parsed);
    }
    Ok(value.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_password_modes_hashing() {
        for (pw, no_pw, salt, encrypted, exp_sid, exp_room) in [
            (
                None,
                false,
                "vdo.ninja",
                true,
                "camera808d64",
                "50aab7d004271263",
            ),
            (
                Some(""),
                false,
                "vdo.ninja",
                true,
                "camera808d64",
                "50aab7d004271263",
            ),
            (
                Some(" \t\n "),
                false,
                "vdo.ninja",
                true,
                "camera808d64",
                "50aab7d004271263",
            ),
            (None, true, "vdo.ninja", false, "camera", "room"),
            (
                Some("false"),
                false,
                "vdo.ninja",
                true,
                "camerabcefac",
                "3bb7f7fabba0e860",
            ),
            (
                Some("0"),
                false,
                "vdo.ninja",
                true,
                "camera0385ca",
                "8700df80ae821046",
            ),
            (
                Some("off"),
                false,
                "vdo.ninja",
                true,
                "camera48eb64",
                "4942d815961cd7ac",
            ),
            (
                Some("true"),
                false,
                "vdo.ninja",
                true,
                "camera106b8d",
                "7450bd458762923a",
            ),
            (
                Some(" café & literal%20 "),
                false,
                "vdo.ninja",
                true,
                "camera7f9a3b",
                "0fb409f7e795f484",
            ),
            (
                None,
                false,
                "example.com",
                true,
                "camerab59479",
                "9469db3527e26bd7",
            ),
            (None, true, "example.com", false, "camera", "room"),
            (
                Some("false"),
                false,
                "example.com",
                true,
                "camera735b11",
                "b0fd48945b019f37",
            ),
            (
                Some(" café & literal%20 "),
                false,
                "example.com",
                true,
                "camerac610d3",
                "5b2480b779624bc8",
            ),
            (
                Some("0"),
                false,
                "",
                true,
                "camera0385ca",
                "8700df80ae821046",
            ),
        ] {
            let mode = PasswordMode::from_parts(pw, no_pw).unwrap();
            assert_eq!(mode.is_encrypted(), encrypted);
            assert_eq!(hash_stream_id_for_mode("camera", &mode, salt), exp_sid);
            assert_eq!(hash_room_for_mode("room", &mode, salt), exp_room);
        }
    }
}
