use std::fmt;

use serde::{Deserialize, Serialize};

use super::validation::{
    validate_bitrate_kbps, validate_signaling_url, validate_stun_url, validate_turn_url,
};
use crate::error::{EmumbleError, Result};

pub const DEFAULT_VDO_SIGNALING_URL: &str = "wss://wss.vdo.ninja";
pub const MIN_CUSTOM_BITRATE_KBPS: u32 = 100;
pub const MAX_CUSTOM_BITRATE_KBPS: u32 = 100_000;

/// Configured TURN relay server entry with redacted credentials in [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawTurnServerConfig")]
pub struct TurnServerConfig {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

#[derive(Deserialize)]
struct RawTurnServerConfig {
    url: String,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    credential: Option<String>,
}

impl TryFrom<RawTurnServerConfig> for TurnServerConfig {
    type Error = EmumbleError;

    fn try_from(raw: RawTurnServerConfig) -> Result<Self> {
        let cfg = Self {
            url: raw.url,
            username: raw.username,
            credential: raw.credential,
        };
        cfg.validate()?;
        Ok(cfg)
    }
}

impl TurnServerConfig {
    pub fn new(
        url: impl Into<String>,
        username: Option<String>,
        credential: Option<String>,
    ) -> Result<Self> {
        let cfg = Self {
            url: url.into(),
            username,
            credential,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<()> {
        validate_turn_url(&self.url)?;
        if let Some(u) = &self.username
            && u.chars().any(char::is_control)
        {
            return Err(EmumbleError::validation(
                "TURN username cannot contain control characters",
            ));
        }
        if let Some(c) = &self.credential
            && c.chars().any(char::is_control)
        {
            return Err(EmumbleError::validation(
                "TURN credential cannot contain control characters",
            ));
        }
        Ok(())
    }
}

impl fmt::Debug for TurnServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redacted_credential = self.credential.as_ref().map(|_| "[REDACTED]");
        f.debug_struct("TurnServerConfig")
            .field("url", &self.url)
            .field("username", &self.username)
            .field("credential", &redacted_credential)
            .finish()
    }
}

/// Default VDO.ninja screen-share quality preset.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VdoPreset {
    #[default]
    P720_30,
    P720_60,
    P1080_30,
    P1080_60,
    Source,
    Custom {
        bitrate_kbps: u32,
    },
}

/// Alias matching design documentation terminology.
pub type VideoPreset = VdoPreset;

impl VdoPreset {
    pub fn validate(&self) -> Result<()> {
        if let Self::Custom { bitrate_kbps } = self {
            validate_bitrate_kbps(*bitrate_kbps)?;
        }
        Ok(())
    }
}

/// Preferred hardware or software video encoder backend for screen sharing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VdoEncoderPreference {
    #[default]
    Auto,
    Nvenc,
    Vaapi,
    Qsv,
    Amf,
    MediaFoundation,
    Software,
}

/// Alias matching design documentation terminology.
pub type EncoderPreference = VdoEncoderPreference;

/// Persisted VDO.ninja signaling, ICE/TURN, encoding preset, and audio capture settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawVdoSettings")]
pub struct VdoSettings {
    // Declare scalar fields before table/array-of-table fields for TOML 0.8 ordering.
    #[serde(default = "default_signaling_url")]
    pub signaling_url: String,
    #[serde(default)]
    pub preferred_encoder: VdoEncoderPreference,
    #[serde(default)]
    pub include_system_audio: bool,
    #[serde(default)]
    pub auto_pause_preview_in_background: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_bitrate_kbps: Option<u32>,
    #[serde(default)]
    pub stun_servers: Vec<String>,
    #[serde(default)]
    pub default_preset: VdoPreset,
    #[serde(default)]
    pub turn_servers: Vec<TurnServerConfig>,
}

fn default_signaling_url() -> String {
    DEFAULT_VDO_SIGNALING_URL.to_owned()
}

impl Default for VdoSettings {
    fn default() -> Self {
        Self {
            signaling_url: default_signaling_url(),
            preferred_encoder: VdoEncoderPreference::default(),
            include_system_audio: false,
            auto_pause_preview_in_background: true,
            custom_bitrate_kbps: None,
            stun_servers: Vec::new(),
            default_preset: VdoPreset::default(),
            turn_servers: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(default)]
struct RawVdoSettings {
    signaling_url: String,
    preferred_encoder: VdoEncoderPreference,
    include_system_audio: bool,
    auto_pause_preview_in_background: bool,
    custom_bitrate_kbps: Option<u32>,
    stun_servers: Vec<String>,
    default_preset: VdoPreset,
    turn_servers: Vec<TurnServerConfig>,
}

impl Default for RawVdoSettings {
    fn default() -> Self {
        let d = VdoSettings::default();
        Self {
            signaling_url: d.signaling_url,
            preferred_encoder: d.preferred_encoder,
            include_system_audio: d.include_system_audio,
            auto_pause_preview_in_background: d.auto_pause_preview_in_background,
            custom_bitrate_kbps: d.custom_bitrate_kbps,
            stun_servers: d.stun_servers,
            default_preset: d.default_preset,
            turn_servers: d.turn_servers,
        }
    }
}

impl TryFrom<RawVdoSettings> for VdoSettings {
    type Error = EmumbleError;

    fn try_from(raw: RawVdoSettings) -> Result<Self> {
        let settings = Self {
            signaling_url: raw.signaling_url,
            preferred_encoder: raw.preferred_encoder,
            include_system_audio: raw.include_system_audio,
            auto_pause_preview_in_background: raw.auto_pause_preview_in_background,
            custom_bitrate_kbps: raw.custom_bitrate_kbps,
            stun_servers: raw.stun_servers,
            default_preset: raw.default_preset,
            turn_servers: raw.turn_servers,
        };
        settings.validate()?;
        Ok(settings)
    }
}

impl VdoSettings {
    pub fn validate(&self) -> Result<()> {
        validate_signaling_url(&self.signaling_url)?;
        for stun in &self.stun_servers {
            validate_stun_url(stun)?;
        }
        for turn in &self.turn_servers {
            turn.validate()?;
        }
        self.default_preset.validate()?;
        if let Some(kbps) = self.custom_bitrate_kbps {
            validate_bitrate_kbps(kbps)?;
        }
        Ok(())
    }
}
