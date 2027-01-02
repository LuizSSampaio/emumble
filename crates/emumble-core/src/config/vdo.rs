#[cfg(test)]
mod tests;

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::config::validation::{
    reject_control_chars, strip_ascii_prefix, validate_ice_url, validate_strict_nonzero_port,
};
use crate::error::{EmumbleError, Result};
use crate::util::fmt_redacted_opt;

pub const DEFAULT_VDO_SIGNALING_URL: &str = "wss://wss.vdo.ninja";
pub const MIN_CUSTOM_BITRATE_KBPS: u32 = 100;
pub const MAX_CUSTOM_BITRATE_KBPS: u32 = 100_000;

fn validate_bitrate_kbps(kbps: u32) -> Result<()> {
    if !(MIN_CUSTOM_BITRATE_KBPS..=MAX_CUSTOM_BITRATE_KBPS).contains(&kbps) {
        return Err(EmumbleError::validation(format!(
            "custom video bitrate must be in {MIN_CUSTOM_BITRATE_KBPS}..={MAX_CUSTOM_BITRATE_KBPS} kbps, got {kbps}"
        )));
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

fn validate_signaling_url(raw: &str) -> Result<()> {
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
            validate_strict_nonzero_port("VDO signaling_url", port_str)?;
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
                validate_strict_nonzero_port("VDO signaling_url", port_str)?;
                host
            }
            None => authority,
        };
        validate_hostname(host)?;
    }
    Ok(())
}

/// Configured TURN relay server entry with redacted credentials in [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawTurnServerConfig")]
pub struct TurnServerConfig {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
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
        validate_ice_url("TURN", &self.url, "turn:", "turns:")?;
        if let Some(u) = &self.username {
            reject_control_chars("TURN username", u)?;
        }
        if let Some(c) = &self.credential {
            reject_control_chars("TURN credential", c)?;
        }
        Ok(())
    }
}

impl fmt::Debug for TurnServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TurnServerConfig")
            .field("url", &self.url)
            .field("username", &self.username)
            .field("credential", &fmt_redacted_opt(&self.credential))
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

/// Persisted VDO.ninja signaling, ICE/TURN, encoding preset, and audio capture settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawVdoSettings")]
pub struct VdoSettings {
    // Declare scalar fields before table/array-of-table fields for TOML 0.8 ordering.
    pub signaling_url: String,
    pub preferred_encoder: VdoEncoderPreference,
    pub include_system_audio: bool,
    pub auto_pause_preview_in_background: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_bitrate_kbps: Option<u32>,
    pub stun_servers: Vec<String>,
    pub default_preset: VdoPreset,
    pub turn_servers: Vec<TurnServerConfig>,
}

impl Default for VdoSettings {
    fn default() -> Self {
        Self {
            signaling_url: DEFAULT_VDO_SIGNALING_URL.to_owned(),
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
            validate_ice_url("STUN", stun, "stun:", "stuns:")?;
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
