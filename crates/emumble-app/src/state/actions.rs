//! UI actions dispatched from pure Rune views and tests into [`AppState`].

mod bookmarks;
mod chat;
mod dispatch;
mod helpers;
mod settings;
mod stage;
mod tree;

use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use emumble_core::{
    AppSettingsSnapshot, CaptureSourceDto, ClientCertAlgorithmDto, IdentityFormatDto, IdentityId,
    MumbleBanEntry, ServerId,
};

use super::AppState;
use super::models::{ChatTab, ContextTarget, SettingsTab, StageLayout};

/// Every user- or test-triggered UI action handled without blocking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiAction {
    OpenBookmarks,
    CloseBookmarks,
    OpenBookmarkEditor(Option<ServerId>),
    CloseBookmarkEditor,
    SaveBookmarkEditor,
    AddBookmarkCredential,
    RemoveBookmarkCredential(usize),
    ToggleBookmarkAutoConnect,
    DeleteBookmark(ServerId),
    MoveBookmark {
        id: ServerId,
        offset: i8,
    },
    ConnectBookmark(ServerId),
    ConnectBookmarkCredential {
        id: ServerId,
        index: usize,
    },
    ConnectQuick,
    PingBookmark(ServerId),
    PingAllBookmarks,
    AcceptTofu {
        remember: bool,
    },
    RejectTofu,
    OpenIdentityManager,
    CloseIdentityManager,
    GenerateIdentity {
        label: String,
        common_name: String,
        algorithm: ClientCertAlgorithmDto,
        passphrase: Option<String>,
    },
    ImportIdentity {
        label: String,
        format: IdentityFormatDto,
        bytes: Vec<u8>,
        passphrase: Option<String>,
    },
    ExportIdentity {
        id: IdentityId,
        format: IdentityFormatDto,
        passphrase: Option<String>,
    },
    RemoveIdentity {
        id: IdentityId,
    },
    UnlockIdentity {
        id: IdentityId,
        passphrase: String,
    },
    ToggleChannelExpanded(u32),
    SetChannelExpanded {
        channel_id: u32,
        expanded: bool,
    },
    SelectChannel(u32),
    JoinChannel(u32),
    ShowChannelInfo(u32),
    CloseChannelInfo,
    OpenContextMenu(ContextTarget),
    CloseContextMenu,
    SetLocalUserVolume {
        session: u32,
        gain_millis: u16,
    },
    SetLocalUserMuted {
        session: u32,
        muted: bool,
    },
    ToggleLocalUserMuted(u32),
    RequestUserStats {
        session: u32,
        stats_only: bool,
    },
    OpenPrivateChat(u32),
    AdminSetMute {
        session: u32,
        muted: bool,
    },
    AdminSetDeaf {
        session: u32,
        deaf: bool,
    },
    AdminSetPrioritySpeaker {
        session: u32,
        enabled: bool,
    },
    AdminSetSuppress {
        session: u32,
        suppressed: bool,
    },
    AdminMoveToChannel {
        session: u32,
        channel_id: u32,
    },
    AdminRegisterUser {
        session: u32,
    },
    AdminKick {
        session: u32,
        reason: Option<String>,
    },
    AdminBan {
        session: u32,
        reason: Option<String>,
    },
    OpenKickBanDialog {
        session: u32,
        ban: bool,
    },
    SubmitKickBanDialog,
    CloseKickBanDialog,
    OpenChannelEditor(Option<u32>),
    RemoveChannel(u32),
    SubmitChannelEditor,
    CloseChannelEditor,
    OpenBanList,
    CloseBanList,
    ReplaceBanList(Vec<MumbleBanEntry>),
    SwitchChatTab(ChatTab),
    SendChat,
    SetComposer(String),
    RecallOlder,
    RecallNewer,
    WatchStream {
        stream_id: String,
        password: Option<String>,
    },
    StopWatchingStream(String),
    SubmitStreamPassword {
        stream_id: String,
        password: String,
    },
    CopyStreamLink(String),
    SetStageLayout(StageLayout),
    FocusStream(String),
    ClearFocusedStream,
    ToggleStreamStats(String),
    SetStreamGain {
        stream_id: String,
        gain_millis: u16,
    },
    SetStreamMuted {
        stream_id: String,
        muted: bool,
    },
    ToggleStageFullscreen,
    OpenSharePicker,
    CloseSharePicker,
    RefreshCaptureSources,
    SelectShareSource(String),
    ToggleShareSystemAudio,
    SetSharePreset(VdoPreset),
    SetShareEncoder(VdoEncoderPreference),
    SetSharePassword(String),
    StartSharing,
    StopSharing,
    ToggleShareAudioMute,
    OpenSettings,
    CloseSettings,
    SelectSettingsTab(SettingsTab),
    UpdateSettingsDraft(AppSettingsSnapshot),
    SaveSettings,
    ResetSettingsDraft,
    TogglePttCapture,
    CompletePttCapture(String),
    StartAudioPreview,
    StopAudioPreview,
    SetSelfMute(bool),
    SetSelfDeaf(bool),
    ToggleSelfMute,
    ToggleSelfDeaf,
    Disconnect,
    ShowWindow,
    HideWindow,
    Quit,
    CaptureSourcesLoaded(Vec<CaptureSourceDto>),
}
