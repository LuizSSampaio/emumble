//! UI actions dispatched from pure Rune views and tests into [`AppState`].

mod bookmarks;
mod chat;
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
    DeleteBookmark(ServerId),
    MoveBookmark {
        id: ServerId,
        offset: i8,
    },
    ConnectBookmark(ServerId),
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

impl AppState {
    /// Applies `action` to the pure UI state and queues any backend commands/effects.
    pub fn dispatch(&mut self, action: UiAction) -> bool {
        match action {
            action @ (UiAction::OpenBookmarks
            | UiAction::CloseBookmarks
            | UiAction::OpenBookmarkEditor(_)
            | UiAction::CloseBookmarkEditor
            | UiAction::SaveBookmarkEditor
            | UiAction::DeleteBookmark(_)
            | UiAction::MoveBookmark { .. }
            | UiAction::ConnectBookmark(_)
            | UiAction::ConnectQuick
            | UiAction::PingBookmark(_)
            | UiAction::PingAllBookmarks
            | UiAction::AcceptTofu { .. }
            | UiAction::RejectTofu
            | UiAction::OpenIdentityManager
            | UiAction::CloseIdentityManager
            | UiAction::GenerateIdentity { .. }
            | UiAction::ImportIdentity { .. }
            | UiAction::ExportIdentity { .. }
            | UiAction::RemoveIdentity { .. }
            | UiAction::UnlockIdentity { .. }) => bookmarks::dispatch(self, action),
            action @ (UiAction::ToggleChannelExpanded(_)
            | UiAction::SetChannelExpanded { .. }
            | UiAction::SelectChannel(_)
            | UiAction::JoinChannel(_)
            | UiAction::ShowChannelInfo(_)
            | UiAction::CloseChannelInfo
            | UiAction::OpenContextMenu(_)
            | UiAction::CloseContextMenu
            | UiAction::SetLocalUserVolume { .. }
            | UiAction::SetLocalUserMuted { .. }
            | UiAction::ToggleLocalUserMuted(_)
            | UiAction::RequestUserStats { .. }
            | UiAction::OpenPrivateChat(_)
            | UiAction::AdminSetMute { .. }
            | UiAction::AdminSetDeaf { .. }
            | UiAction::AdminSetPrioritySpeaker { .. }
            | UiAction::AdminSetSuppress { .. }
            | UiAction::AdminMoveToChannel { .. }
            | UiAction::AdminRegisterUser { .. }
            | UiAction::AdminKick { .. }
            | UiAction::AdminBan { .. }
            | UiAction::OpenKickBanDialog { .. }
            | UiAction::SubmitKickBanDialog
            | UiAction::CloseKickBanDialog
            | UiAction::OpenChannelEditor(_)
            | UiAction::RemoveChannel(_)
            | UiAction::SubmitChannelEditor
            | UiAction::CloseChannelEditor
            | UiAction::OpenBanList
            | UiAction::CloseBanList
            | UiAction::ReplaceBanList(_)) => tree::dispatch(self, action),
            action @ (UiAction::SwitchChatTab(_)
            | UiAction::SendChat
            | UiAction::SetComposer(_)
            | UiAction::RecallOlder
            | UiAction::RecallNewer
            | UiAction::WatchStream { .. }
            | UiAction::StopWatchingStream(_)
            | UiAction::SubmitStreamPassword { .. }
            | UiAction::CopyStreamLink(_)) => chat::dispatch(self, action),
            action @ (UiAction::SetStageLayout(_)
            | UiAction::FocusStream(_)
            | UiAction::ClearFocusedStream
            | UiAction::ToggleStreamStats(_)
            | UiAction::SetStreamGain { .. }
            | UiAction::SetStreamMuted { .. }
            | UiAction::ToggleStageFullscreen
            | UiAction::OpenSharePicker
            | UiAction::CloseSharePicker
            | UiAction::RefreshCaptureSources
            | UiAction::SelectShareSource(_)
            | UiAction::ToggleShareSystemAudio
            | UiAction::SetSharePreset(_)
            | UiAction::SetShareEncoder(_)
            | UiAction::SetSharePassword(_)
            | UiAction::StartSharing
            | UiAction::StopSharing
            | UiAction::ToggleShareAudioMute
            | UiAction::CaptureSourcesLoaded(_)) => stage::dispatch(self, action),
            action @ (UiAction::OpenSettings
            | UiAction::CloseSettings
            | UiAction::SelectSettingsTab(_)
            | UiAction::UpdateSettingsDraft(_)
            | UiAction::SaveSettings
            | UiAction::ResetSettingsDraft
            | UiAction::TogglePttCapture
            | UiAction::CompletePttCapture(_)
            | UiAction::StartAudioPreview
            | UiAction::StopAudioPreview
            | UiAction::SetSelfMute(_)
            | UiAction::SetSelfDeaf(_)
            | UiAction::ToggleSelfMute
            | UiAction::ToggleSelfDeaf
            | UiAction::Disconnect
            | UiAction::ShowWindow
            | UiAction::HideWindow
            | UiAction::Quit) => settings::dispatch(self, action),
        }
    }
}
