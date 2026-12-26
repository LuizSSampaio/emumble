use std::fmt;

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
}

impl fmt::Debug for AppEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BackendReady => f.write_str("BackendReady"),
            Self::ConnectionStateChanged(phase) => f
                .debug_tuple("ConnectionStateChanged")
                .field(phase)
                .finish(),
            Self::TofuChallenge {
                endpoint,
                cert,
                previous_sha256,
            } => f
                .debug_struct("TofuChallenge")
                .field("endpoint", endpoint)
                .field("cert", cert)
                .field("previous_sha256", previous_sha256)
                .finish(),
            Self::TofuCertDetails {
                endpoint,
                sha256_hex,
                san,
            } => f
                .debug_struct("TofuCertDetails")
                .field("endpoint", endpoint)
                .field("sha256_hex", sha256_hex)
                .field("san", san)
                .finish(),
            Self::Notification { level, message } => f
                .debug_struct("Notification")
                .field("level", level)
                .field("message", message)
                .finish(),
            Self::ServerPingSucceeded { endpoint, summary } => f
                .debug_struct("ServerPingSucceeded")
                .field("endpoint", endpoint)
                .field("summary", summary)
                .finish(),
            Self::ServerPingFailed { endpoint, reason } => f
                .debug_struct("ServerPingFailed")
                .field("endpoint", endpoint)
                .field("reason", reason)
                .finish(),
            Self::ServerSynced(snapshot) => f.debug_tuple("ServerSynced").field(snapshot).finish(),
            Self::ChannelUpdated(ch) => f.debug_tuple("ChannelUpdated").field(ch).finish(),
            Self::ChannelRemoved { channel_id } => f
                .debug_struct("ChannelRemoved")
                .field("channel_id", channel_id)
                .finish(),
            Self::UserUpdated(user) => f.debug_tuple("UserUpdated").field(user).finish(),
            Self::UserRemoved {
                session,
                actor,
                reason,
                ban,
            } => f
                .debug_struct("UserRemoved")
                .field("session", session)
                .field("actor", actor)
                .field("reason", reason)
                .field("ban", ban)
                .finish(),
            Self::ServerConfigUpdated(cfg) => {
                f.debug_tuple("ServerConfigUpdated").field(cfg).finish()
            }
            Self::PermissionsUpdated {
                channel_id,
                permissions,
            } => f
                .debug_struct("PermissionsUpdated")
                .field("channel_id", channel_id)
                .field("permissions", permissions)
                .finish(),
            Self::PermissionDenied(denied) => {
                f.debug_tuple("PermissionDenied").field(denied).finish()
            }
            Self::TextMessageReceived(msg) => {
                f.debug_tuple("TextMessageReceived").field(msg).finish()
            }
            Self::UserStatsReceived(stats) => {
                f.debug_tuple("UserStatsReceived").field(stats).finish()
            }
            Self::UserListReceived(list) => f.debug_tuple("UserListReceived").field(list).finish(),
            Self::BanListReceived(bans) => f.debug_tuple("BanListReceived").field(bans).finish(),
            Self::VoiceTransportChanged(kind) => {
                f.debug_tuple("VoiceTransportChanged").field(kind).finish()
            }
            Self::SpeakerVoiceState { session, speaking } => f
                .debug_struct("SpeakerVoiceState")
                .field("session", session)
                .field("speaking", speaking)
                .finish(),
            Self::VoiceLinkMetrics(metrics) => {
                f.debug_tuple("VoiceLinkMetrics").field(metrics).finish()
            }
            Self::ClientIdentitiesUpdated(list) => f
                .debug_tuple("ClientIdentitiesUpdated")
                .field(list)
                .finish(),
            Self::ClientIdentityExported { id, format, bytes } => f
                .debug_struct("ClientIdentityExported")
                .field("id", id)
                .field("format", format)
                .field("bytes_len", &bytes.len())
                .field("bytes", &"[REDACTED]")
                .finish(),
            Self::AudioDevicesUpdated { inputs, outputs } => f
                .debug_struct("AudioDevicesUpdated")
                .field("inputs", inputs)
                .field("outputs", outputs)
                .finish(),
            Self::AudioMeterUpdated(meter) => {
                f.debug_tuple("AudioMeterUpdated").field(meter).finish()
            }
            Self::AudioMixerUpdated(mixer) => {
                f.debug_tuple("AudioMixerUpdated").field(mixer).finish()
            }
            Self::AudioHealthUpdated(health) => {
                f.debug_tuple("AudioHealthUpdated").field(health).finish()
            }
            Self::PttStatusChanged(status) => {
                f.debug_tuple("PttStatusChanged").field(status).finish()
            }
        }
    }
}
