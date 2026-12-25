use serde::{Deserialize, Serialize};

use crate::error::{EmumbleError, Result};
use crate::ids::{ServerId, UserKey, UserOverrideKey};

pub const MIN_USER_VOLUME: f32 = 0.0;
pub const MAX_USER_VOLUME: f32 = 2.0;
pub const DEFAULT_USER_VOLUME: f32 = 1.0;

fn default_user_volume() -> f32 {
    DEFAULT_USER_VOLUME
}

/// Validates that a per-user volume multiplier is finite and within `0.0..=2.0`.
pub fn validate_user_volume(volume: f32) -> Result<f32> {
    if !volume.is_finite() {
        return Err(EmumbleError::validation(
            "user override volume must be a finite number",
        ));
    }
    if !(MIN_USER_VOLUME..=MAX_USER_VOLUME).contains(&volume) {
        return Err(EmumbleError::validation(format!(
            "user override volume must be in {MIN_USER_VOLUME}..={MAX_USER_VOLUME}, got {volume}"
        )));
    }
    Ok(volume)
}

/// Rejects non-finite volume values and clamps finite values into `0.0..=2.0`.
pub fn clamp_user_volume(volume: f32) -> Result<f32> {
    if !volume.is_finite() {
        return Err(EmumbleError::validation(
            "user override volume must be a finite number",
        ));
    }
    Ok(volume.clamp(MIN_USER_VOLUME, MAX_USER_VOLUME))
}

pub(super) fn canonical_override_key(key: &UserOverrideKey) -> Result<UserOverrideKey> {
    let server_id = ServerId::parse(key.server_id.as_str())?;
    let user = match &key.user {
        UserKey::CertHash(hash) => UserKey::cert_hash(hash)?,
        UserKey::Name(name) => UserKey::name(name)?,
    };
    Ok(UserOverrideKey::new(server_id, user))
}

/// Local volume multiplier and mute preference for a remote user on a server.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawUserLocalOverride")]
pub struct UserLocalOverride {
    pub volume: f32,
    pub muted: bool,
}

#[derive(Deserialize)]
#[serde(default)]
struct RawUserLocalOverride {
    #[serde(default = "default_user_volume")]
    volume: f32,
    #[serde(default)]
    muted: bool,
}

impl Default for RawUserLocalOverride {
    fn default() -> Self {
        Self {
            volume: DEFAULT_USER_VOLUME,
            muted: false,
        }
    }
}

impl Default for UserLocalOverride {
    fn default() -> Self {
        Self {
            volume: DEFAULT_USER_VOLUME,
            muted: false,
        }
    }
}

impl TryFrom<RawUserLocalOverride> for UserLocalOverride {
    type Error = EmumbleError;

    fn try_from(raw: RawUserLocalOverride) -> Result<Self> {
        Self::new(raw.volume, raw.muted)
    }
}

impl UserLocalOverride {
    /// Creates a validated override, rejecting `NaN`, `±inf`, or values outside `0.0..=2.0`.
    pub fn new(volume: f32, muted: bool) -> Result<Self> {
        Ok(Self {
            volume: validate_user_volume(volume)?,
            muted,
        })
    }

    /// Creates an override by rejecting non-finite floats and clamping finite values to `0.0..=2.0`.
    pub fn new_clamped(volume: f32, muted: bool) -> Result<Self> {
        Ok(Self {
            volume: clamp_user_volume(volume)?,
            muted,
        })
    }

    pub fn validate(&self) -> Result<()> {
        validate_user_volume(self.volume)?;
        Ok(())
    }

    pub fn is_default(&self) -> bool {
        self.volume == DEFAULT_USER_VOLUME && !self.muted
    }

    pub fn as_tuple(&self) -> (f32, bool) {
        (self.volume, self.muted)
    }
}
