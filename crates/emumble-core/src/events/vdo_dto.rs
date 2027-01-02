use std::fmt;

use serde::{Deserialize, Serialize};

use crate::config::{VdoEncoderPreference, VdoPreset};
use crate::error::{EmumbleError, Result};
use crate::util::fmt_redacted_opt;

/// Lifecycle state of the VDO.ninja WebSocket signaling connection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VdoSignalingStateDto {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
    Disconnecting,
}

/// Lifecycle state of a single VDO.ninja media stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VdoStreamStateDto {
    #[default]
    Announced,
    Negotiating,
    Active,
    Stopped,
    Failed,
}

/// Role of a local or remote VDO.ninja stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VdoRoleDto {
    Publish,
    Subscribe,
}

/// Video codec negotiated or requested for a VDO.ninja WebRTC stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VdoVideoCodecDto {
    H264,
    Vp8,
    Vp9,
    Av1,
}

/// Quantized real-time WebRTC media transport metrics snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VdoMetricsDto {
    pub rtt_ms: u32,
    pub bitrate_kbps: u32,
    pub fps_centi: u32,
    pub width: u32,
    pub height: u32,
    pub packet_loss_bp: u16,
    pub ice_state: String,
}

/// Detailed metadata describing a VDO.ninja signaling stream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VdoStreamInfoDto {
    pub stream_id: String,
    pub room_id: String,
    pub label: String,
    pub peer_id: Option<String>,
    pub publisher_name: Option<String>,
    pub role: VdoRoleDto,
    pub state: VdoStreamStateDto,
    pub channel_id: Option<u32>,
    pub has_audio: bool,
    pub password_protected: bool,
    pub video_codec: Option<VdoVideoCodecDto>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(default)]
    pub generation: Option<u64>,
}

/// Channel-scoped VDO.ninja stream entry exposed to the UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VdoChannelStreamDto {
    pub stream_id: String,
    pub channel_id: u32,
    pub publisher_session: Option<u32>,
    pub publisher_name: Option<String>,
    pub label: String,
    pub quality_summary: String,
    pub has_audio: bool,
    pub password_protected: bool,
    pub unlocked: bool,
    pub subscribed: bool,
    pub local_owned: bool,
    pub invite_url: String,
    pub audio_gain_millis: u16,
    pub audio_muted: bool,
}

/// Policy controlling an active local screen share when switching Mumble channels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VdoChannelSwitchPolicy {
    #[default]
    TearDown,
    ReAdvertise,
}

/// Parameters for starting a local VDO.ninja screen share.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VdoPublishStartDto {
    pub source_id: String,
    pub label: String,
    pub channel_id: Option<u32>,
    pub preset: VdoPreset,
    pub encoder: VdoEncoderPreference,
    pub codec: Option<VdoVideoCodecDto>,
    pub include_system_audio: bool,
    pub password: Option<String>,
    #[serde(default)]
    pub no_password: bool,
    pub include_password_in_invite: bool,
    #[serde(default)]
    pub channel_switch_policy: VdoChannelSwitchPolicy,
}

impl VdoPublishStartDto {
    /// Validates password mode consistency and video preset bounds.
    pub fn validate(&self) -> Result<()> {
        if self.no_password && self.password.is_some() {
            return Err(EmumbleError::validation(
                "cannot specify a password when no_password is true",
            ));
        }
        self.preset.validate()
    }
}

impl fmt::Debug for VdoPublishStartDto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VdoPublishStartDto")
            .field("source_id", &self.source_id)
            .field("label", &self.label)
            .field("channel_id", &self.channel_id)
            .field("preset", &self.preset)
            .field("encoder", &self.encoder)
            .field("codec", &self.codec)
            .field("include_system_audio", &self.include_system_audio)
            .field("password", &fmt_redacted_opt(&self.password))
            .field("no_password", &self.no_password)
            .field(
                "include_password_in_invite",
                &self.include_password_in_invite,
            )
            .field("channel_switch_policy", &self.channel_switch_policy)
            .finish()
    }
}

/// Parameters for subscribing to a remote VDO.ninja stream.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VdoSubscribeArgsDto {
    pub stream_id: String,
    pub channel_id: Option<u32>,
    pub password: Option<String>,
    #[serde(default)]
    pub no_password: bool,
    #[serde(default)]
    pub watch_gen: Option<u64>,
}

impl VdoSubscribeArgsDto {
    /// Validates password mode consistency.
    pub fn validate(&self) -> Result<()> {
        if self.no_password && self.password.is_some() {
            return Err(EmumbleError::validation(
                "cannot specify a password when no_password is true",
            ));
        }
        Ok(())
    }
}

impl fmt::Debug for VdoSubscribeArgsDto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VdoSubscribeArgsDto")
            .field("stream_id", &self.stream_id)
            .field("channel_id", &self.channel_id)
            .field("password", &fmt_redacted_opt(&self.password))
            .field("no_password", &self.no_password)
            .field("watch_gen", &self.watch_gen)
            .finish()
    }
}

/// Kind of capturable screen source exposed to the share picker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureSourceKindDto {
    #[default]
    Monitor,
    Window,
}

/// Preview thumbnail for a capturable monitor or window.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureThumbnailDto {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub rgba8: Vec<u8>,
}

impl fmt::Debug for CaptureThumbnailDto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CaptureThumbnailDto")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bytes_len", &self.rgba8.len())
            .finish()
    }
}

/// Metadata for one monitor or window in the share picker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureSourceDto {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub kind: CaptureSourceKindDto,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<CaptureThumbnailDto>,
}
