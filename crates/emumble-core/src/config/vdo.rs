use std::fmt;

use serde::{Deserialize, Serialize};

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

fn validate_bitrate_kbps(kbps: u32) -> Result<()> {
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
    Ok(())
}

fn validate_stun_url(raw: &str) -> Result<()> {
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

fn validate_turn_url(raw: &str) -> Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_presets_roundtrip_and_redaction() {
        let def = VdoSettings::default();
        assert_eq!(def.signaling_url, "wss://wss.vdo.ninja");
        assert!(def.stun_servers.is_empty());
        assert!(def.turn_servers.is_empty());
        assert_eq!(def.default_preset, VdoPreset::P720_30);
        assert_eq!(def.custom_bitrate_kbps, None);
        assert_eq!(def.preferred_encoder, VdoEncoderPreference::Auto);
        assert!(!def.include_system_audio);
        def.validate().expect("default vdo settings valid");

        let full = VdoSettings {
            signaling_url: "wss://relay.example.org/ws".to_owned(),
            preferred_encoder: VdoEncoderPreference::Nvenc,
            include_system_audio: true,
            custom_bitrate_kbps: Some(6_000),
            stun_servers: vec!["stun:stun.example.org:3478".to_owned()],
            default_preset: VdoPreset::Custom { bitrate_kbps: 4500 },
            turn_servers: vec![
                TurnServerConfig::new(
                    "turns:turn.example.org:5349?transport=tcp",
                    Some("alice".to_owned()),
                    Some("super-secret-turn-cred".to_owned()),
                )
                .expect("turn"),
            ],
        };

        let debug = format!("{full:?}");
        assert!(!debug.contains("super-secret-turn-cred"), "debug={debug}");
        assert!(debug.contains("Some(\"[REDACTED]\")"), "debug={debug}");
        assert!(debug.contains("alice"), "debug={debug}");

        let empty_cred = TurnServerConfig {
            url: "turn:turn.example.org:3478".to_owned(),
            username: None,
            credential: Some(String::new()),
        };
        assert!(format!("{empty_cred:?}").contains("Some(\"[REDACTED]\")"));

        let no_cred = TurnServerConfig {
            url: "turn:turn.example.org:3478".to_owned(),
            username: None,
            credential: None,
        };
        assert!(!format!("{no_cred:?}").contains("[REDACTED]"));

        let toml_text = toml::to_string_pretty(&full).expect("toml ser");
        let decoded_toml: VdoSettings = toml::from_str(&toml_text).expect("toml de");
        assert_eq!(decoded_toml, full);

        let json_text = serde_json::to_string(&full).expect("json ser");
        let decoded_json: VdoSettings = serde_json::from_str(&json_text).expect("json de");
        assert_eq!(decoded_json, full);

        for preset in [
            VdoPreset::P720_30,
            VdoPreset::P720_60,
            VdoPreset::P1080_30,
            VdoPreset::P1080_60,
            VdoPreset::Source,
            VdoPreset::Custom { bitrate_kbps: 2500 },
        ] {
            let s = VdoSettings {
                default_preset: preset,
                ..VdoSettings::default()
            };
            let t = toml::to_string_pretty(&s).expect("preset toml");
            assert_eq!(toml::from_str::<VdoSettings>(&t).expect("preset de"), s);
        }

        // Partial TOML fills defaults and ignores unknown fields.
        let partial: VdoSettings =
            toml::from_str("include_system_audio = true\nfuture_flag = 1\n").expect("partial");
        assert_eq!(partial.signaling_url, DEFAULT_VDO_SIGNALING_URL);
        assert!(partial.include_system_audio);
    }

    #[test]
    fn validates_urls_and_bitrate_bounds() {
        for ok_ws in [
            "wss://wss.vdo.ninja",
            "ws://127.0.0.1:8080/signal",
            "WSS://SIGNAL.EXAMPLE.ORG",
        ] {
            let s = VdoSettings {
                signaling_url: ok_ws.to_owned(),
                ..VdoSettings::default()
            };
            assert!(s.validate().is_ok(), "expected ok for {ok_ws:?}");
        }

        for bad_ws in [
            "",
            "   ",
            "https://wss.vdo.ninja",
            "http://localhost:8080",
            "ftp://example.org",
            "wss://",
            "wss:///path",
            "wss://:443",
            "wss://host with space",
            "wss://host\n",
            " wss://wss.vdo.ninja",
        ] {
            let s = VdoSettings {
                signaling_url: bad_ws.to_owned(),
                ..VdoSettings::default()
            };
            assert!(s.validate().is_err(), "expected error for {bad_ws:?}");
        }

        for bad_stun in [
            "",
            "http://stun.example.org",
            "stun:",
            "stun::3478",
            "stun:host space",
        ] {
            let s = VdoSettings {
                stun_servers: vec![bad_stun.to_owned()],
                ..VdoSettings::default()
            };
            assert!(
                s.validate().is_err(),
                "expected stun error for {bad_stun:?}"
            );
        }

        for bad_turn in [
            "",
            "stun:example.org:3478",
            "turn:",
            "turns:?transport=tcp",
            "turn:host\0",
        ] {
            assert!(
                TurnServerConfig::new(bad_turn, None, None).is_err(),
                "expected turn error for {bad_turn:?}"
            );
        }

        let mut bad_bitrate = VdoSettings {
            default_preset: VdoPreset::Custom { bitrate_kbps: 0 },
            ..VdoSettings::default()
        };
        assert!(bad_bitrate.validate().is_err());
        bad_bitrate.default_preset = VdoPreset::P720_30;
        bad_bitrate.custom_bitrate_kbps = Some(MAX_CUSTOM_BITRATE_KBPS + 1);
        assert!(bad_bitrate.validate().is_err());
    }
}
