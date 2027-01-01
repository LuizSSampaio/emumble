use serde::{Deserialize, Serialize};

use super::audio_dto::AudioSettingsUpdateDto;
use super::identity_dto::{ClientCertAlgorithmDto, IdentityFormatDto};
use super::mumble_actions::{
    AdminUserAction, ChannelCreateSpec, ChannelEditSpec, ChatTarget, VoiceTargetChannelSpec,
};
use super::mumble_state::MumbleBanEntry;
use super::vdo_dto::{VdoPublishStartDto, VdoSubscribeArgsDto};
use crate::config::ServerBookmark;
use crate::ids::{IdentityId, ServerEndpointKey, ServerId, UserKey};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum BackendCommand {
    Connect {
        bookmark_id: Option<ServerId>,
        endpoint: ServerEndpointKey,
        username: String,
        password: Option<String>,
        identity_id: Option<IdentityId>,
    },
    Disconnect,
    TofuDecision {
        endpoint: ServerEndpointKey,
        sha256_hex: String,
        remember: bool,
        accept: bool,
    },
    Shutdown,
    PingServer {
        endpoint: ServerEndpointKey,
    },
    JoinChannel {
        channel_id: u32,
    },
    SetSelfMute(bool),
    SetSelfDeaf(bool),
    SetComment {
        html: String,
    },
    SendTextMessage {
        target: ChatTarget,
        html: String,
    },
    RequestUserStats {
        session: u32,
        stats_only: bool,
    },
    QueryUserList,
    QueryBanList,
    QueryPermissions {
        channel_id: u32,
    },
    QueryAcl {
        channel_id: u32,
    },
    KickUser {
        session: u32,
        reason: Option<String>,
    },
    BanUser {
        session: u32,
        reason: Option<String>,
    },
    ReplaceBanList {
        bans: Vec<MumbleBanEntry>,
    },
    AdminUser {
        session: u32,
        action: AdminUserAction,
    },
    RegisterSelf,
    CreateChannel(ChannelCreateSpec),
    EditChannel(ChannelEditSpec),
    RemoveChannel {
        channel_id: u32,
    },
    UpdateRegisteredUser {
        user_id: u32,
        name: Option<String>,
    },
    SetAccessTokens {
        tokens: Vec<String>,
    },
    ConfigureVoiceTarget {
        target_id: u8,
        sessions: Vec<u32>,
        channels: Vec<VoiceTargetChannelSpec>,
    },
    SetActiveVoiceTarget(u8),
    SetVoiceJitterTargetMs(u16),
    GenerateClientIdentity {
        label: String,
        common_name: String,
        algorithm: ClientCertAlgorithmDto,
        passphrase: Option<String>,
    },
    ImportClientIdentity {
        label: String,
        format: IdentityFormatDto,
        bytes: Vec<u8>,
        passphrase: Option<String>,
    },
    ExportClientIdentity {
        id: IdentityId,
        format: IdentityFormatDto,
        passphrase: Option<String>,
    },
    UnlockClientIdentity {
        id: IdentityId,
        passphrase: String,
    },
    RefreshAudioDevices,
    ApplyAudioSettings(AudioSettingsUpdateDto),
    SetMasterOutputGainMillis(u16),
    SetParticipantGainMillis {
        user: UserKey,
        gain_millis: u16,
    },
    SetParticipantMuted {
        user: UserKey,
        muted: bool,
    },
    SetPttActive(bool),
    StartAudioPreview,
    StopAudioPreview,
    StartScreenShare(VdoPublishStartDto),
    StopScreenShare,
    SetLocalSharePreviewPaused(bool),
    SubscribeVdoStream(VdoSubscribeArgsDto),
    UnsubscribeVdoStream {
        stream_id: String,
    },
    SetVdoStreamGainMillis {
        stream_id: String,
        gain_millis: u16,
    },
    SetVdoStreamMuted {
        stream_id: String,
        muted: bool,
    },
    AddBookmark(ServerBookmark),
    UpdateBookmark(ServerBookmark),
    RemoveBookmark {
        id: ServerId,
    },
    ReorderBookmarks {
        ordered_ids: Vec<ServerId>,
    },
    ApplySettings(super::settings_dto::AppSettingsSnapshot),
    ApplyVdoSettings(crate::config::VdoSettings),
    ApplyUiSettings(crate::config::UiSettings),
    SaveColorScheme(Box<crate::config::ColorScheme>),
    DeleteColorScheme {
        id: String,
    },
    RefreshCaptureSources,
    RemoveClientIdentity {
        id: IdentityId,
    },
    CheckForUpdates {
        auto_install: bool,
    },
    InstallUpdate,
}
