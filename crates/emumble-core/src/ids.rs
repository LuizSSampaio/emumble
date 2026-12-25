mod endpoint_key;
mod identity_id;
mod server_id;
mod user_key;

#[cfg(test)]
mod tests;

pub use endpoint_key::ServerEndpointKey;
pub use identity_id::IdentityId;
pub use server_id::ServerId;
pub use user_key::{UserKey, UserOverrideKey};

use crate::error::{EmumbleError, Result};

fn validate_safe_ascii_id(kind: &str, raw: &str) -> Result<String> {
    if raw.is_empty() {
        return Err(EmumbleError::validation(format!("{kind} cannot be empty")));
    }
    if !raw
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(EmumbleError::validation(format!(
            "{kind} must contain only ASCII letters, digits, '_', or '-': {raw:?}"
        )));
    }
    Ok(raw.to_owned())
}
