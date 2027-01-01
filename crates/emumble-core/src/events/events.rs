use serde::{Deserialize, Serialize};

use super::audio_dto::{
    AudioDeviceDto, AudioEngineHealthDto, AudioMeterDto, AudioMixerTelemetryDto,
    PttRegistrationStatusDto,
};
use super::identity_dto::{ClientIdentitySummary, IdentityFormatDto};
use super::models::{ConnectionPhase, NoticeLevel, TrustedServerCertSummary};
use super::mumble_actions::SanitizedTextMessage;
use super::mumble_state::{
    MumbleBanEntry, MumbleChannel, MumblePermissionDenied, MumbleRegisteredUser,
    MumbleServerConfig, MumbleServerSnapshot, MumbleUser, MumbleUserStats, ServerPingSummary,
    VoiceLinkMetrics, VoiceTransportKind,
};
use super::vdo_dto::{VdoChannelStreamDto, VdoMetricsDto, VdoSignalingStateDto, VdoStreamInfoDto};
use crate::config::ServerBookmark;
use crate::ids::{IdentityId, ServerEndpointKey};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum AppEvent {
    BackendReady,
    ConnectionStateChanged(ConnectionPhase),
    TofuChallenge {
        endpoint: ServerEndpointKey,
        cert: TrustedServerCertSummary,
        previous_sha256: Option<String>,
    },
    TofuCertDetails {
        endpoint: ServerEndpointKey,
        sha256_hex: String,
        san: Vec<String>,
    },
    Notification {
        level: NoticeLevel,
        message: String,
    },
    ServerPingSucceeded {
        endpoint: ServerEndpointKey,
        summary: ServerPingSummary,
    },
    ServerPingFailed {
        endpoint: ServerEndpointKey,
        reason: String,
    },
    ServerSynced(MumbleServerSnapshot),
    ChannelUpdated(MumbleChannel),
    ChannelRemoved {
        channel_id: u32,
    },
    UserUpdated(MumbleUser),
    UserRemoved {
        session: u32,
        actor: Option<u32>,
        reason: Option<String>,
        ban: bool,
    },
    ServerConfigUpdated(MumbleServerConfig),
    PermissionsUpdated {
        channel_id: u32,
        permissions: u32,
    },
    PermissionDenied(MumblePermissionDenied),
    TextMessageReceived(SanitizedTextMessage),
    UserStatsReceived(MumbleUserStats),
    UserListReceived(Vec<MumbleRegisteredUser>),
    BanListReceived(Vec<MumbleBanEntry>),
    VoiceTransportChanged(VoiceTransportKind),
    SpeakerVoiceState {
        session: u32,
        speaking: bool,
    },
    VoiceLinkMetrics(VoiceLinkMetrics),
    ClientIdentitiesUpdated(Vec<ClientIdentitySummary>),
    ClientIdentityExported {
        id: IdentityId,
        format: IdentityFormatDto,
        bytes: Vec<u8>,
    },
    AudioDevicesUpdated {
        inputs: Vec<AudioDeviceDto>,
        outputs: Vec<AudioDeviceDto>,
    },
    AudioMeterUpdated(AudioMeterDto),
    AudioMixerUpdated(AudioMixerTelemetryDto),
    AudioHealthUpdated(AudioEngineHealthDto),
    PttStatusChanged(PttRegistrationStatusDto),
    VdoSignalingStateChanged(VdoSignalingStateDto),
    VdoDiscoveredStreamsUpdated {
        channel_id: u32,
        streams: Vec<VdoChannelStreamDto>,
    },
    VdoStreamUpdated(VdoStreamInfoDto),
    VdoStreamMetricsUpdated {
        stream_id: String,
        metrics: VdoMetricsDto,
    },
    VdoStreamFrameAvailable {
        stream_id: String,
        width: u32,
        height: u32,
        pts_us: u64,
    },
    VdoPasswordRequired {
        stream_id: String,
    },
    BookmarksUpdated(Vec<ServerBookmark>),
    SettingsUpdated(super::settings_dto::AppSettingsSnapshot),
    ColorSchemesUpdated(Vec<crate::config::ColorScheme>),
    UpdateStatusChanged(super::update_dto::UpdateStatusDto),
    CaptureSourcesUpdated {
        sources: Vec<super::settings_dto::CaptureSourceDto>,
        #[serde(default)]
        has_native_display_selector: bool,
    },
    CaptureThumbnailUpdated {
        source_id: String,
        thumbnail: super::settings_dto::CaptureThumbnailDto,
    },
}
