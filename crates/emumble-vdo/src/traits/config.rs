//! VDO.ninja signaling config, ICE server config, and secret-redacting request DTOs.

use std::fmt;

use super::service::{MAX_STREAM_ID_LEN, VdoError};
use super::types::{VdoRoomId, VdoVideoCodec};
use super::validation::{
    validate_ice_url, validate_label, validate_optional_non_empty, validate_optional_secret,
    validate_safe_token, validate_signaling_url,
};

/// Default VDO.ninja WebSocket signaling endpoint (`wss://wss.vdo.ninja`).
pub const DEFAULT_SIGNALING_URL: &str = "wss://wss.vdo.ninja";

/// ICE (STUN/TURN) server configuration with redacted credential formatting.
#[derive(Clone, PartialEq, Eq)]
pub struct VdoIceServer {
    pub urls: Vec<String>,
    pub username: Option<String>,
    pub credential: Option<String>,
}

impl fmt::Debug for VdoIceServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VdoIceServer")
            .field("urls", &self.urls)
            .field("username", &self.username)
            .field(
                "credential",
                &self.credential.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

impl VdoIceServer {
    /// Validates that at least one valid STUN/TURN URL is present and optional fields are clean.
    pub fn validate(&self) -> Result<(), VdoError> {
        if self.urls.is_empty() {
            return Err(VdoError::Validation(
                "ICE server must contain at least one URL".to_owned(),
            ));
        }
        for url in &self.urls {
            validate_ice_url(url)?;
        }
        validate_optional_non_empty("ice_username", self.username.as_deref())?;
        validate_optional_secret("ice_credential", self.credential.as_deref())?;
        Ok(())
    }
}

/// Connection configuration for VDO.ninja signaling and ICE servers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VdoSignalingConfig {
    pub signaling_url: String,
    pub ice_servers: Vec<VdoIceServer>,
    pub connect_timeout_ms: u64,
}

impl Default for VdoSignalingConfig {
    fn default() -> Self {
        Self {
            signaling_url: DEFAULT_SIGNALING_URL.to_owned(),
            ice_servers: Vec::new(),
            connect_timeout_ms: 15_000,
        }
    }
}

impl VdoSignalingConfig {
    /// Validates signaling URL (`ws://` or `wss://`), ICE servers, and timeout.
    pub fn validate(&self) -> Result<(), VdoError> {
        validate_signaling_url(&self.signaling_url)?;
        for server in &self.ice_servers {
            server.validate()?;
        }
        if self.connect_timeout_ms == 0 {
            return Err(VdoError::Validation(
                "connect_timeout_ms must be > 0".to_owned(),
            ));
        }
        Ok(())
    }

    /// Returns `true` when `signaling_url` uses the TLS-secured `wss://` scheme.
    pub fn is_tls(&self) -> bool {
        self.signaling_url
            .split_once("://")
            .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("wss"))
    }
}

/// Request payload to publish a local stream into a VDO.ninja room.
#[derive(Clone, PartialEq, Eq)]
pub struct VdoPublishRequest {
    pub room_id: VdoRoomId,
    pub stream_id: String,
    pub label: String,
    pub channel_id: Option<u32>,
    pub has_audio: bool,
    pub password: Option<String>,
    pub preferred_codec: Option<VdoVideoCodec>,
}

impl fmt::Debug for VdoPublishRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VdoPublishRequest")
            .field("room_id", &self.room_id)
            .field("stream_id", &self.stream_id)
            .field("label", &self.label)
            .field("channel_id", &self.channel_id)
            .field("has_audio", &self.has_audio)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .field("preferred_codec", &self.preferred_codec)
            .finish()
    }
}

impl VdoPublishRequest {
    /// Validates stream identifier, label, and optional stream password.
    pub fn validate(&self) -> Result<(), VdoError> {
        validate_safe_token("stream_id", &self.stream_id, MAX_STREAM_ID_LEN)?;
        validate_label(&self.label)?;
        validate_optional_secret("password", self.password.as_deref())?;
        Ok(())
    }
}

/// Request payload to subscribe to a remote stream inside a VDO.ninja room.
#[derive(Clone, PartialEq, Eq)]
pub struct VdoSubscribeRequest {
    pub room_id: VdoRoomId,
    pub stream_id: String,
    pub password: Option<String>,
}

impl fmt::Debug for VdoSubscribeRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VdoSubscribeRequest")
            .field("room_id", &self.room_id)
            .field("stream_id", &self.stream_id)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

impl VdoSubscribeRequest {
    /// Validates stream identifier and optional stream password.
    pub fn validate(&self) -> Result<(), VdoError> {
        validate_safe_token("stream_id", &self.stream_id, MAX_STREAM_ID_LEN)?;
        validate_optional_secret("password", self.password.as_deref())?;
        Ok(())
    }
}
