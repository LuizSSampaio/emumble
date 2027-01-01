//! VDO.ninja room identifier, state enums, stream metadata, and WebRTC metrics DTOs.

use std::fmt;
use std::str::FromStr;

use super::service::{MAX_ROOM_ID_LEN, MAX_STREAM_ID_LEN, VdoError};
use super::validation::{validate_label, validate_optional_non_empty, validate_safe_token};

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
    pub generation: Option<u64>,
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
            generation: None,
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
