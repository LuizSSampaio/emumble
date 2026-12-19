//! VDO.ninja signaling, room/stream DTOs, secret-redacting requests, and coordinator traits.

use std::fmt;
use std::future::Future;
use std::net::Ipv6Addr;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::Arc;

use emumble_core::error::EmumbleError;
use emumble_core::events::{NoopUiWaker, UiWaker};
use thiserror::Error;
use tokio::sync::watch;
use tracing::debug;

/// Dyn-compatible pinned future alias for asynchronous VDO.ninja operations.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Default VDO.ninja WebSocket signaling endpoint (`wss://wss.vdo.ninja`).
pub const DEFAULT_SIGNALING_URL: &str = "wss://wss.vdo.ninja";
/// Maximum allowed length in bytes for a [`VdoRoomId`].
pub const MAX_ROOM_ID_LEN: usize = 64;
/// Maximum allowed length in bytes for a VDO.ninja stream identifier.
pub const MAX_STREAM_ID_LEN: usize = 64;
/// Maximum allowed length in bytes for a human-readable stream label.
pub const MAX_LABEL_LEN: usize = 256;

/// Errors produced by the VDO.ninja domain crate.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum VdoError {
    #[error("vdo coordinator operation is not yet implemented: {0}")]
    Unimplemented(&'static str),

    #[error("vdo validation failed: {0}")]
    Validation(String),

    #[error("invalid vdo signaling state for {operation}: current state is {state:?}")]
    InvalidState {
        operation: &'static str,
        state: VdoSignalingState,
    },

    #[error("vdo stream not found: {0}")]
    StreamNotFound(String),
}

impl From<VdoError> for EmumbleError {
    fn from(err: VdoError) -> Self {
        Self::Vdo(err.to_string())
    }
}

fn validate_safe_token(kind: &str, raw: &str, max_len: usize) -> Result<(), VdoError> {
    if raw.is_empty() {
        return Err(VdoError::Validation(format!("{kind} must not be empty")));
    }
    if raw.len() > max_len {
        return Err(VdoError::Validation(format!(
            "{kind} length {} exceeds maximum {max_len}",
            raw.len()
        )));
    }
    if !raw
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(VdoError::Validation(format!(
            "{kind} must contain only ASCII alphanumeric characters, '_', or '-'"
        )));
    }
    Ok(())
}

fn validate_label(raw: &str) -> Result<(), VdoError> {
    if raw.trim().is_empty() {
        return Err(VdoError::Validation("label must not be empty".to_owned()));
    }
    if raw.chars().any(char::is_control) {
        return Err(VdoError::Validation(
            "label must not contain control characters".to_owned(),
        ));
    }
    if raw.len() > MAX_LABEL_LEN {
        return Err(VdoError::Validation(format!(
            "label length {} exceeds maximum {MAX_LABEL_LEN}",
            raw.len()
        )));
    }
    Ok(())
}

fn validate_optional_secret(kind: &str, value: Option<&str>) -> Result<(), VdoError> {
    if let Some(secret) = value {
        if secret.is_empty() {
            return Err(VdoError::Validation(format!(
                "{kind} must not be empty when provided"
            )));
        }
        if secret.chars().any(char::is_control) {
            return Err(VdoError::Validation(format!(
                "{kind} must not contain control characters"
            )));
        }
    }
    Ok(())
}

fn validate_optional_non_empty(kind: &str, value: Option<&str>) -> Result<(), VdoError> {
    if let Some(text) = value {
        if text.trim().is_empty() {
            return Err(VdoError::Validation(format!(
                "{kind} must not be empty when provided"
            )));
        }
        if text.chars().any(char::is_control) {
            return Err(VdoError::Validation(format!(
                "{kind} must not contain control characters"
            )));
        }
    }
    Ok(())
}

fn validate_port(port_str: &str) -> Result<u16, VdoError> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(VdoError::Validation(format!(
            "signaling URL port '{port_str}' must be a decimal integer in 1..=65535"
        )));
    }
    let port: u16 = port_str.parse().map_err(|_| {
        VdoError::Validation(format!(
            "signaling URL port '{port_str}' overflows 1..=65535"
        ))
    })?;
    if port == 0 {
        return Err(VdoError::Validation(
            "signaling URL port must be > 0".to_owned(),
        ));
    }
    Ok(port)
}

fn validate_signaling_url(raw: &str) -> Result<(), VdoError> {
    if raw.is_empty() || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(VdoError::Validation(
            "signaling URL must be non-empty and contain no whitespace or control characters"
                .to_owned(),
        ));
    }
    let (scheme, rest) = raw.split_once("://").ok_or_else(|| {
        VdoError::Validation("signaling URL must include a `ws://` or `wss://` scheme".to_owned())
    })?;
    if !scheme.eq_ignore_ascii_case("wss") && !scheme.eq_ignore_ascii_case("ws") {
        return Err(VdoError::Validation(format!(
            "signaling URL scheme '{scheme}' must be 'ws' or 'wss'"
        )));
    }

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return Err(VdoError::Validation(
            "signaling URL must include a host".to_owned(),
        ));
    }
    if authority.contains('@') {
        return Err(VdoError::Validation(
            "signaling URL must not contain embedded userinfo credentials".to_owned(),
        ));
    }

    if let Some(after_bracket) = authority.strip_prefix('[') {
        let (ip_str, suffix) = after_bracket.split_once(']').ok_or_else(|| {
            VdoError::Validation("signaling URL has unclosed IPv6 bracket".to_owned())
        })?;
        ip_str.parse::<Ipv6Addr>().map_err(|_| {
            VdoError::Validation(format!(
                "signaling URL contains invalid IPv6 host '{ip_str}'"
            ))
        })?;
        if !suffix.is_empty() {
            let port_str = suffix.strip_prefix(':').ok_or_else(|| {
                VdoError::Validation(
                    "signaling URL IPv6 authority suffix must be `:<port>`".to_owned(),
                )
            })?;
            let _ = validate_port(port_str)?;
        }
    } else {
        if authority.contains('[') || authority.contains(']') {
            return Err(VdoError::Validation(
                "signaling URL contains unexpected bracket character".to_owned(),
            ));
        }
        let host = match authority.split_once(':') {
            Some((h, port_str)) => {
                if port_str.contains(':') {
                    return Err(VdoError::Validation(
                        "signaling URL IPv6 literals must be enclosed in brackets".to_owned(),
                    ));
                }
                let _ = validate_port(port_str)?;
                h
            }
            None => authority,
        };
        if host.is_empty()
            || host.starts_with('.')
            || host.ends_with('.')
            || host.contains("..")
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        {
            return Err(VdoError::Validation(format!(
                "signaling URL contains invalid host '{host}'"
            )));
        }
    }

    Ok(())
}

fn validate_ice_url(raw: &str) -> Result<(), VdoError> {
    if raw.is_empty() || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(VdoError::Validation(
            "ICE server URL must be non-empty and contain no whitespace or control characters"
                .to_owned(),
        ));
    }
    let (scheme, rest) = raw.split_once(':').ok_or_else(|| {
        VdoError::Validation("ICE server URL must include a scheme (`stun:`/`turn:`)".to_owned())
    })?;
    if !scheme.eq_ignore_ascii_case("stun")
        && !scheme.eq_ignore_ascii_case("stuns")
        && !scheme.eq_ignore_ascii_case("turn")
        && !scheme.eq_ignore_ascii_case("turns")
    {
        return Err(VdoError::Validation(format!(
            "ICE server URL scheme '{scheme}' must be stun, stuns, turn, or turns"
        )));
    }
    let target = rest.split_once('?').map_or(rest, |(t, _)| t);
    if target.trim().is_empty() {
        return Err(VdoError::Validation(
            "ICE server URL must include a server target".to_owned(),
        ));
    }
    Ok(())
}

/// Validated, case-preserving VDO.ninja room identifier (`[A-Za-z0-9_-]+`, max 64 bytes).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VdoRoomId(String);

impl VdoRoomId {
    /// Constructs a validated room identifier without trimming or altering case.
    pub fn new(raw: impl AsRef<str>) -> Result<Self, VdoError> {
        let value = raw.as_ref();
        validate_safe_token("room_id", value, MAX_ROOM_ID_LEN)?;
        Ok(Self(value.to_owned()))
    }

    /// Parses and validates a room identifier from a string slice.
    pub fn parse(raw: &str) -> Result<Self, VdoError> {
        Self::new(raw)
    }

    /// Returns the validated room identifier string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consumes this identifier and returns the inner `String`.
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for VdoRoomId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for VdoRoomId {
    type Err = VdoError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl AsRef<str> for VdoRoomId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl TryFrom<String> for VdoRoomId {
    type Error = VdoError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        validate_safe_token("room_id", &value, MAX_ROOM_ID_LEN)?;
        Ok(Self(value))
    }
}

impl TryFrom<&str> for VdoRoomId {
    type Error = VdoError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::parse(value)
    }
}

impl From<VdoRoomId> for String {
    fn from(id: VdoRoomId) -> Self {
        id.0
    }
}

/// Lifecycle state of the VDO.ninja WebSocket signaling connection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum VdoSignalingState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
    Disconnecting,
}

/// Role of a local or remote VDO.ninja stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VdoRole {
    Publish,
    Subscribe,
}

/// Lifecycle state of a single VDO.ninja media stream.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum VdoStreamState {
    #[default]
    Announced,
    Negotiating,
    Active,
    Stopped,
    Failed,
}

/// Video codec negotiated or requested for a VDO.ninja WebRTC stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VdoVideoCodec {
    H264,
    Vp8,
    Vp9,
    Av1,
}

/// Metadata describing an active or discovered VDO.ninja stream in a Mumble channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamAnnouncement {
    pub stream_id: String,
    pub label: String,
    pub channel_id: u32,
    pub has_audio: bool,
    pub password_protected: bool,
}

impl StreamAnnouncement {
    /// Builds a channel announcement from `info` using an explicit Mumble `channel_id`.
    pub fn from_stream_info(info: &VdoStreamInfo, channel_id: u32) -> Self {
        Self {
            stream_id: info.stream_id.clone(),
            label: info.label.clone(),
            channel_id,
            has_audio: info.has_audio,
            password_protected: info.password_protected,
        }
    }
}

/// Detailed metadata describing a VDO.ninja signaling stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VdoStreamInfo {
    pub stream_id: String,
    pub room_id: VdoRoomId,
    pub label: String,
    pub peer_id: Option<String>,
    pub publisher_name: Option<String>,
    pub role: VdoRole,
    pub state: VdoStreamState,
    pub channel_id: Option<u32>,
    pub has_audio: bool,
    pub password_protected: bool,
    pub video_codec: Option<VdoVideoCodec>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl VdoStreamInfo {
    /// Validates stream identifier, label, optional peer/publisher metadata, and dimensions.
    pub fn validate(&self) -> Result<(), VdoError> {
        validate_safe_token("stream_id", &self.stream_id, MAX_STREAM_ID_LEN)?;
        validate_label(&self.label)?;
        validate_optional_non_empty("peer_id", self.peer_id.as_deref())?;
        validate_optional_non_empty("publisher_name", self.publisher_name.as_deref())?;
        if self.width == Some(0) {
            return Err(VdoError::Validation(
                "stream width must be > 0 when present".to_owned(),
            ));
        }
        if self.height == Some(0) {
            return Err(VdoError::Validation(
                "stream height must be > 0 when present".to_owned(),
            ));
        }
        Ok(())
    }

    /// Converts to a [`StreamAnnouncement`] only if an explicit `channel_id` is known.
    ///
    /// Never fabricates channel `0` (Mumble Root) when `channel_id` is `None`.
    pub fn to_announcement(&self) -> Option<StreamAnnouncement> {
        self.channel_id.map(|channel_id| StreamAnnouncement {
            stream_id: self.stream_id.clone(),
            label: self.label.clone(),
            channel_id,
            has_audio: self.has_audio,
            password_protected: self.password_protected,
        })
    }

    /// Builds a validated [`VdoStreamInfo`] from a channel [`StreamAnnouncement`].
    pub fn from_announcement(
        announcement: &StreamAnnouncement,
        room_id: VdoRoomId,
        role: VdoRole,
    ) -> Result<Self, VdoError> {
        let info = Self {
            stream_id: announcement.stream_id.clone(),
            room_id,
            label: announcement.label.clone(),
            peer_id: None,
            publisher_name: None,
            role,
            state: VdoStreamState::Announced,
            channel_id: Some(announcement.channel_id),
            has_audio: announcement.has_audio,
            password_protected: announcement.password_protected,
            video_codec: None,
            width: None,
            height: None,
        };
        info.validate()?;
        Ok(info)
    }
}

impl TryFrom<&VdoStreamInfo> for StreamAnnouncement {
    type Error = VdoError;

    fn try_from(info: &VdoStreamInfo) -> Result<Self, Self::Error> {
        info.to_announcement().ok_or_else(|| {
            VdoError::Validation("cannot create StreamAnnouncement without channel_id".to_owned())
        })
    }
}

/// Real-time WebRTC media transport telemetry snapshot.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WebRtcMetrics {
    pub rtt_ms: u32,
    pub bitrate_kbps: u32,
    pub fps: f32,
    pub width: u32,
    pub height: u32,
    pub packet_loss_pct: f32,
}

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

/// Dyn-compatible asynchronous boundary for VDO.ninja signaling and WebRTC streams.
pub trait VdoCoordinator: Send + Sync {
    /// Starts publishing a local stream and produces its channel announcement metadata.
    fn start_publish(
        &self,
        stream_id: String,
        label: String,
    ) -> BoxFuture<'_, Result<StreamAnnouncement, EmumbleError>>;

    /// Stops publishing the specified local stream.
    fn stop_publish(&self, stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>>;

    /// Subscribes to a remote stream with an optional password.
    fn subscribe(
        &self,
        stream_id: String,
        password: Option<String>,
    ) -> BoxFuture<'_, Result<(), EmumbleError>>;

    /// Returns the latest transport metrics for a stream, if active.
    fn metrics(&self, stream_id: &str) -> Option<WebRtcMetrics>;

    /// Returns the current signaling connection state.
    fn signaling_state(&self) -> VdoSignalingState {
        VdoSignalingState::Disconnected
    }

    /// Returns metadata for all currently known active streams.
    fn active_streams(&self) -> Vec<VdoStreamInfo> {
        Vec::new()
    }

    /// Connects to signaling and joins a VDO.ninja room.
    fn join_room(
        &self,
        config: VdoSignalingConfig,
        room_id: VdoRoomId,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let _ = (config, room_id);
        Box::pin(async { Err(VdoError::Unimplemented("join_room").into()) })
    }

    /// Leaves the specified VDO.ninja room.
    fn leave_room(&self, room_id: VdoRoomId) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let _ = room_id;
        Box::pin(async { Err(VdoError::Unimplemented("leave_room").into()) })
    }

    /// Starts publishing a local stream using structured room and codec metadata.
    fn start_publish_request(
        &self,
        request: VdoPublishRequest,
    ) -> BoxFuture<'_, Result<VdoStreamInfo, EmumbleError>> {
        let _ = request;
        Box::pin(async { Err(VdoError::Unimplemented("start_publish_request").into()) })
    }

    /// Subscribes to a remote stream using structured room metadata.
    fn subscribe_request(
        &self,
        request: VdoSubscribeRequest,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let _ = request;
        Box::pin(async { Err(VdoError::Unimplemented("subscribe_request").into()) })
    }

    /// Stops subscribing to the specified remote stream.
    fn unsubscribe(&self, stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let _ = stream_id;
        Box::pin(async { Err(VdoError::Unimplemented("unsubscribe").into()) })
    }

    /// Disconnects from signaling and tears down active peer sessions.
    fn disconnect(&self) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async { Err(VdoError::Unimplemented("disconnect").into()) })
    }
}

/// Placeholder VDO.ninja coordinator used until Phase 5 signaling and WebRTC wiring lands.
pub struct StubVdoCoordinator {
    signaling_tx: watch::Sender<VdoSignalingState>,
    waker: Arc<dyn UiWaker>,
}

impl StubVdoCoordinator {
    /// Creates a new stub VDO.ninja coordinator with a no-op UI waker.
    pub fn new() -> Self {
        Self::with_waker(Arc::new(NoopUiWaker))
    }

    /// Creates a new stub VDO.ninja coordinator with an injected UI waker.
    ///
    /// The stub never emits spurious wakes on rejected or unimplemented calls.
    pub fn with_waker(waker: Arc<dyn UiWaker>) -> Self {
        let (signaling_tx, _) = watch::channel(VdoSignalingState::Disconnected);
        Self {
            signaling_tx,
            waker,
        }
    }

    /// Returns a watch receiver observing signaling connection state transitions.
    pub fn subscribe_signaling_state(&self) -> watch::Receiver<VdoSignalingState> {
        self.signaling_tx.subscribe()
    }

    /// Returns the injected UI waker reference.
    pub fn waker(&self) -> &dyn UiWaker {
        self.waker.as_ref()
    }
}

impl Default for StubVdoCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for StubVdoCoordinator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StubVdoCoordinator")
            .field("signaling_state", &*self.signaling_tx.borrow())
            .finish_non_exhaustive()
    }
}

impl VdoCoordinator for StubVdoCoordinator {
    fn start_publish(
        &self,
        stream_id: String,
        label: String,
    ) -> BoxFuture<'_, Result<StreamAnnouncement, EmumbleError>> {
        Box::pin(async move {
            validate_safe_token("stream_id", &stream_id, MAX_STREAM_ID_LEN)?;
            validate_label(&label)?;
            debug!(%stream_id, %label, "stub vdo start_publish invoked");
            Err(VdoError::Unimplemented("start_publish").into())
        })
    }

    fn stop_publish(&self, stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            validate_safe_token("stream_id", &stream_id, MAX_STREAM_ID_LEN)?;
            debug!(%stream_id, "stub vdo stop_publish invoked");
            Err(VdoError::Unimplemented("stop_publish").into())
        })
    }

    fn subscribe(
        &self,
        stream_id: String,
        password: Option<String>,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            validate_safe_token("stream_id", &stream_id, MAX_STREAM_ID_LEN)?;
            validate_optional_secret("password", password.as_deref())?;
            let has_password = password.is_some();
            debug!(%stream_id, has_password, "stub vdo subscribe invoked");
            Err(VdoError::Unimplemented("subscribe").into())
        })
    }

    fn metrics(&self, stream_id: &str) -> Option<WebRtcMetrics> {
        debug!(?stream_id, "stub vdo metrics queried");
        None
    }

    fn signaling_state(&self) -> VdoSignalingState {
        *self.signaling_tx.borrow()
    }

    fn active_streams(&self) -> Vec<VdoStreamInfo> {
        Vec::new()
    }

    fn join_room(
        &self,
        config: VdoSignalingConfig,
        room_id: VdoRoomId,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            config.validate()?;
            let signaling_url = config
                .signaling_url
                .split_once(['?', '#'])
                .map_or(config.signaling_url.as_str(), |(base, _)| base);
            debug!(
                %signaling_url,
                ice_server_count = config.ice_servers.len(),
                %room_id,
                "stub vdo join_room invoked"
            );
            Err(VdoError::Unimplemented("join_room").into())
        })
    }

    fn leave_room(&self, room_id: VdoRoomId) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            debug!(%room_id, "stub vdo leave_room invoked");
            Err(VdoError::Unimplemented("leave_room").into())
        })
    }

    fn start_publish_request(
        &self,
        request: VdoPublishRequest,
    ) -> BoxFuture<'_, Result<VdoStreamInfo, EmumbleError>> {
        Box::pin(async move {
            request.validate()?;
            debug!(?request, "stub vdo start_publish_request invoked");
            Err(VdoError::Unimplemented("start_publish_request").into())
        })
    }

    fn subscribe_request(
        &self,
        request: VdoSubscribeRequest,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            request.validate()?;
            debug!(?request, "stub vdo subscribe_request invoked");
            Err(VdoError::Unimplemented("subscribe_request").into())
        })
    }

    fn unsubscribe(&self, stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            validate_safe_token("stream_id", &stream_id, MAX_STREAM_ID_LEN)?;
            debug!(%stream_id, "stub vdo unsubscribe invoked");
            Err(VdoError::Unimplemented("unsubscribe").into())
        })
    }

    fn disconnect(&self) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async {
            debug!("stub vdo disconnect invoked");
            Err(VdoError::Unimplemented("disconnect").into())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashSet};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    struct CountingWaker(AtomicUsize);

    impl UiWaker for CountingWaker {
        fn wake(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct MinimalM1Coordinator;

    impl VdoCoordinator for MinimalM1Coordinator {
        fn start_publish(
            &self,
            _stream_id: String,
            _label: String,
        ) -> BoxFuture<'_, Result<StreamAnnouncement, EmumbleError>> {
            Box::pin(async { Err(VdoError::Unimplemented("start_publish").into()) })
        }

        fn stop_publish(&self, _stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>> {
            Box::pin(async { Err(VdoError::Unimplemented("stop_publish").into()) })
        }

        fn subscribe(
            &self,
            _stream_id: String,
            _password: Option<String>,
        ) -> BoxFuture<'_, Result<(), EmumbleError>> {
            Box::pin(async { Err(VdoError::Unimplemented("subscribe").into()) })
        }

        fn metrics(&self, _stream_id: &str) -> Option<WebRtcMetrics> {
            None
        }
    }

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn stub_reports_no_metrics() {
        let coordinator = StubVdoCoordinator::new();
        assert!(coordinator.metrics("stream-1").is_none());
    }

    #[tokio::test]
    async fn stub_operations_return_vdo_error() {
        let coordinator = StubVdoCoordinator::new();
        let err = coordinator
            .start_publish("stream-1".to_owned(), "Screen".to_owned())
            .await
            .expect_err("stub start_publish must return Err");
        assert!(matches!(err, EmumbleError::Vdo(_)));

        let err = coordinator
            .subscribe("stream-1".to_owned(), Some("secret".to_owned()))
            .await
            .expect_err("stub subscribe must return Err");
        assert!(matches!(err, EmumbleError::Vdo(_)));
    }

    #[test]
    fn vdo_room_id_valid_boundaries_and_traits() {
        let max_id = "a".repeat(MAX_ROOM_ID_LEN);
        for raw in ["room-1", "A_Z-09", "x", max_id.as_str()] {
            let id = VdoRoomId::new(raw).expect("valid room id");
            assert_eq!(id.as_str(), raw);
            assert_eq!(id.as_ref(), raw);
            assert_eq!(id.to_string(), raw);
            assert_eq!(raw.parse::<VdoRoomId>().unwrap(), id);
            assert_eq!(VdoRoomId::try_from(raw).unwrap(), id);
            assert_eq!(VdoRoomId::try_from(raw.to_owned()).unwrap(), id);
            let owned: String = id.clone().into();
            assert_eq!(owned, raw);
            assert_eq!(id.into_inner(), raw);
        }

        let r1 = VdoRoomId::parse("Alpha").unwrap();
        let r2 = VdoRoomId::parse("alpha").unwrap();
        assert_ne!(r1, r2, "room IDs preserve ASCII case");

        let mut btree = BTreeSet::new();
        btree.insert(r1.clone());
        btree.insert(r2.clone());
        assert_eq!(btree.len(), 2);

        let mut hash = HashSet::new();
        hash.insert(r1);
        hash.insert(r2);
        assert_eq!(hash.len(), 2);
    }

    #[test]
    fn vdo_room_id_rejects_invalid_and_oversized() {
        let too_long = "r".repeat(MAX_ROOM_ID_LEN + 1);
        for bad in [
            "",
            too_long.as_str(),
            " room",
            "room ",
            "a b",
            "a/b",
            "a\\b",
            "a?b",
            "a#b",
            "a&b",
            "a=b",
            "a%b",
            "a:b",
            ".",
            "..",
            "room.1",
            "room\0id",
            "room\nid",
            "café",
        ] {
            let err = VdoRoomId::parse(bad).expect_err("invalid room id must fail");
            assert!(
                matches!(err, VdoError::Validation(_)),
                "bad={bad:?}, err={err:?}"
            );
            let core_err: EmumbleError = err.into();
            assert!(matches!(core_err, EmumbleError::Vdo(_)));
        }
    }

    #[test]
    fn vdo_signaling_config_and_ice_validation() {
        let default_cfg = VdoSignalingConfig::default();
        assert_eq!(default_cfg.signaling_url, DEFAULT_SIGNALING_URL);
        assert!(default_cfg.is_tls());
        default_cfg
            .validate()
            .expect("default signaling config valid");

        for valid_url in [
            "wss://wss.vdo.ninja",
            "WSS://example.com:8443/signaling",
            "ws://127.0.0.1:8080",
            "ws://[::1]:8443/ws",
        ] {
            let cfg = VdoSignalingConfig {
                signaling_url: valid_url.to_owned(),
                ice_servers: Vec::new(),
                connect_timeout_ms: 5_000,
            };
            cfg.validate()
                .unwrap_or_else(|e| panic!("url {valid_url} failed: {e}"));
            assert_eq!(
                cfg.is_tls(),
                valid_url.to_ascii_lowercase().starts_with("wss")
            );
        }

        for bad_url in [
            "",
            "http://example.com",
            "https://example.com",
            "wss://",
            "wss:///path",
            "wss://host:0",
            "wss://host:99999",
            "wss://host:+443",
            "wss://user:pass@example.com",
            "wss://[::1",
            "wss://::1:443",
            "wss://[not-ipv6]:443",
            "wss://.example.com",
            "wss://example.com.",
            "wss://example..com",
            "wss://bad host.com",
            "wss://bad!host.com",
            "wss://example.com\n",
        ] {
            let cfg = VdoSignalingConfig {
                signaling_url: bad_url.to_owned(),
                ice_servers: Vec::new(),
                connect_timeout_ms: 5_000,
            };
            assert!(cfg.validate().is_err(), "url {bad_url:?} should fail");
        }

        let zero_timeout = VdoSignalingConfig {
            connect_timeout_ms: 0,
            ..VdoSignalingConfig::default()
        };
        assert!(zero_timeout.validate().is_err());

        for valid_ice in [
            "stun:stun.l.google.com:19302",
            "STUNS:turn.example.com:5349",
            "turn:turn.example.com:3478?transport=udp",
            "turns:turn.example.com:5349?transport=tcp",
        ] {
            let ice = VdoIceServer {
                urls: vec![valid_ice.to_owned()],
                username: Some("user".to_owned()),
                credential: Some("pass with spaces".to_owned()),
            };
            ice.validate()
                .unwrap_or_else(|e| panic!("ice {valid_ice} failed: {e}"));
        }

        assert!(
            VdoIceServer {
                urls: Vec::new(),
                username: None,
                credential: None,
            }
            .validate()
            .is_err()
        );
        assert!(
            VdoIceServer {
                urls: vec!["http://not-ice.example.com".to_owned()],
                username: None,
                credential: None,
            }
            .validate()
            .is_err()
        );
        assert!(
            VdoIceServer {
                urls: vec!["stun:".to_owned()],
                username: None,
                credential: None,
            }
            .validate()
            .is_err()
        );
        assert!(
            VdoIceServer {
                urls: vec!["stun:stun.example.com:3478".to_owned()],
                username: Some("   ".to_owned()),
                credential: None,
            }
            .validate()
            .is_err()
        );
        assert!(
            VdoIceServer {
                urls: vec!["turn:turn.example.com:3478".to_owned()],
                username: Some("u".to_owned()),
                credential: Some(String::new()),
            }
            .validate()
            .is_err()
        );
        assert!(
            VdoIceServer {
                urls: vec!["turn:turn.example.com:3478".to_owned()],
                username: Some("u".to_owned()),
                credential: Some("bad\nsecret".to_owned()),
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn secret_redaction_in_debug() {
        let ice = VdoIceServer {
            urls: vec!["turn:turn.example.com:3478".to_owned()],
            username: Some("alice".to_owned()),
            credential: Some("turn-secret-xyz".to_owned()),
        };
        let ice_dbg = format!("{ice:?}");
        assert!(!ice_dbg.contains("turn-secret-xyz"));
        assert!(ice_dbg.contains("[REDACTED]"));

        let ice_none = VdoIceServer {
            urls: vec!["stun:stun.example.com:3478".to_owned()],
            username: None,
            credential: None,
        };
        assert!(!format!("{ice_none:?}").contains("[REDACTED]"));

        let room = VdoRoomId::parse("room-1").unwrap();
        let pub_req = VdoPublishRequest {
            room_id: room.clone(),
            stream_id: "stream-1".to_owned(),
            label: "Desktop".to_owned(),
            channel_id: Some(7),
            has_audio: true,
            password: Some("pub-secret-123".to_owned()),
            preferred_codec: Some(VdoVideoCodec::H264),
        };
        let pub_dbg = format!("{pub_req:?}");
        assert!(!pub_dbg.contains("pub-secret-123"));
        assert!(pub_dbg.contains("[REDACTED]"));

        let pub_none = VdoPublishRequest {
            password: None,
            ..pub_req
        };
        assert!(!format!("{pub_none:?}").contains("[REDACTED]"));

        let sub_req = VdoSubscribeRequest {
            room_id: room,
            stream_id: "stream-1".to_owned(),
            password: Some("sub-secret-456".to_owned()),
        };
        let sub_dbg = format!("{sub_req:?}");
        assert!(!sub_dbg.contains("sub-secret-456"));
        assert!(sub_dbg.contains("[REDACTED]"));

        let sub_none = VdoSubscribeRequest {
            password: None,
            ..sub_req
        };
        assert!(!format!("{sub_none:?}").contains("[REDACTED]"));
    }

    #[test]
    fn stream_announcement_and_info_conversions() {
        let ann = StreamAnnouncement {
            stream_id: "screen-1".to_owned(),
            label: "Main Monitor".to_owned(),
            channel_id: 42,
            has_audio: true,
            password_protected: true,
        };
        let room = VdoRoomId::parse("lobby").unwrap();
        let info = VdoStreamInfo::from_announcement(&ann, room.clone(), VdoRole::Subscribe)
            .expect("valid stream info");
        assert_eq!(info.channel_id, Some(42));
        assert_eq!(info.state, VdoStreamState::Announced);
        assert_eq!(info.to_announcement(), Some(ann.clone()));
        assert_eq!(StreamAnnouncement::try_from(&info).unwrap(), ann);

        let no_channel = VdoStreamInfo {
            channel_id: None,
            ..info.clone()
        };
        assert!(no_channel.to_announcement().is_none());
        assert!(matches!(
            StreamAnnouncement::try_from(&no_channel),
            Err(VdoError::Validation(_))
        ));
        assert_eq!(StreamAnnouncement::from_stream_info(&no_channel, 42), ann);

        let mut bad = info;
        bad.width = Some(0);
        assert!(bad.validate().is_err());
        bad.width = Some(1920);
        bad.peer_id = Some("   ".to_owned());
        assert!(bad.validate().is_err());
        bad.peer_id = None;
        bad.stream_id = "bad/id".to_owned();
        assert!(bad.validate().is_err());
        bad.stream_id = "ok-1".to_owned();
        bad.label = "   ".to_owned();
        assert!(bad.validate().is_err());
    }

    #[tokio::test]
    async fn stub_validation_precedes_unimplemented() {
        let waker = Arc::new(CountingWaker(AtomicUsize::new(0)));
        let coord = StubVdoCoordinator::with_waker(waker.clone());
        let room = VdoRoomId::parse("room-1").unwrap();

        let err = coord
            .start_publish("bad/id".to_owned(), "Screen".to_owned())
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

        let err = coord
            .start_publish("stream-1".to_owned(), "   ".to_owned())
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

        let err = coord.stop_publish("".to_owned()).await.unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

        let err = coord
            .subscribe("stream-1".to_owned(), Some(String::new()))
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

        let err = coord
            .join_room(
                VdoSignalingConfig {
                    signaling_url: "http://bad".to_owned(),
                    ..VdoSignalingConfig::default()
                },
                room.clone(),
            )
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

        let err = coord
            .start_publish_request(VdoPublishRequest {
                room_id: room.clone(),
                stream_id: "stream-1".to_owned(),
                label: "   ".to_owned(),
                channel_id: None,
                has_audio: false,
                password: None,
                preferred_codec: None,
            })
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

        let err = coord
            .subscribe_request(VdoSubscribeRequest {
                room_id: room.clone(),
                stream_id: "bad id".to_owned(),
                password: None,
            })
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

        let err = coord.unsubscribe("bad.id".to_owned()).await.unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("validation failed")));

        // Valid calls return unimplemented.
        let err = coord.stop_publish("stream-1".to_owned()).await.unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("not yet implemented")));
        let err = coord
            .join_room(VdoSignalingConfig::default(), room.clone())
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("not yet implemented")));
        let err = coord.leave_room(room).await.unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("not yet implemented")));
        let err = coord.disconnect().await.unwrap_err();
        assert!(matches!(err, EmumbleError::Vdo(ref m) if m.contains("not yet implemented")));

        assert_eq!(waker.0.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn dyn_vdo_coordinator_send_sync_and_tokio_dispatch() {
        assert_send_sync::<VdoRoomId>();
        assert_send_sync::<VdoStreamInfo>();
        assert_send_sync::<VdoSignalingConfig>();
        assert_send_sync::<VdoIceServer>();
        assert_send_sync::<VdoPublishRequest>();
        assert_send_sync::<VdoSubscribeRequest>();
        assert_send_sync::<StubVdoCoordinator>();
        assert_send_sync::<Arc<dyn VdoCoordinator>>();

        let waker = Arc::new(CountingWaker(AtomicUsize::new(0)));
        let stub = Arc::new(StubVdoCoordinator::with_waker(waker.clone()));
        let rx = stub.subscribe_signaling_state();
        assert_eq!(*rx.borrow(), VdoSignalingState::Disconnected);
        assert_eq!(stub.signaling_state(), VdoSignalingState::Disconnected);
        assert!(stub.active_streams().is_empty());

        let coord: Arc<dyn VdoCoordinator> = stub;
        let handle = tokio::spawn(async move { coord.stop_publish("stream-1".to_owned()).await });
        let err = handle.await.expect("task joined").expect_err("returns err");
        assert!(matches!(err, EmumbleError::Vdo(_)));
        assert_eq!(waker.0.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn minimal_m1_implementor_uses_defaults() {
        let minimal = MinimalM1Coordinator;
        let coord: &dyn VdoCoordinator = &minimal;
        let room = VdoRoomId::parse("room-1").unwrap();
        assert_eq!(coord.signaling_state(), VdoSignalingState::Disconnected);
        assert!(coord.active_streams().is_empty());
        assert!(matches!(
            coord
                .join_room(VdoSignalingConfig::default(), room.clone())
                .await
                .unwrap_err(),
            EmumbleError::Vdo(_)
        ));
        assert!(matches!(
            coord.leave_room(room.clone()).await.unwrap_err(),
            EmumbleError::Vdo(_)
        ));
        assert!(matches!(
            coord
                .start_publish_request(VdoPublishRequest {
                    room_id: room.clone(),
                    stream_id: "s1".to_owned(),
                    label: "Screen".to_owned(),
                    channel_id: None,
                    has_audio: false,
                    password: None,
                    preferred_codec: None,
                })
                .await
                .unwrap_err(),
            EmumbleError::Vdo(_)
        ));
        assert!(matches!(
            coord
                .subscribe_request(VdoSubscribeRequest {
                    room_id: room,
                    stream_id: "s1".to_owned(),
                    password: None,
                })
                .await
                .unwrap_err(),
            EmumbleError::Vdo(_)
        ));
        assert!(matches!(
            coord.unsubscribe("s1".to_owned()).await.unwrap_err(),
            EmumbleError::Vdo(_)
        ));
        assert!(matches!(
            coord.disconnect().await.unwrap_err(),
            EmumbleError::Vdo(_)
        ));
    }
}
