//! UI actions dispatched from pure Rune views and tests into [`AppState`].

mod action;
mod bookmarks;
mod chat;
mod helpers;
mod panels;
mod settings;
mod stage;
mod tree;

pub use action::UiAction;

use super::AppState;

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
            | UiAction::ClearSettingsSearch
            | UiAction::UpdateSettingsDraft(_)
            | UiAction::SaveSettings
            | UiAction::ResetSettingsDraft
            | UiAction::TogglePttCapture
            | UiAction::CompletePttCapture(_)
            | UiAction::StartAudioPreview
            | UiAction::StopAudioPreview
            | UiAction::RefreshAudioDevices
            | UiAction::SetSelfMute(_)
            | UiAction::SetSelfDeaf(_)
            | UiAction::ToggleSelfMute
            | UiAction::ToggleSelfDeaf
            | UiAction::Disconnect
            | UiAction::ShowWindow
            | UiAction::HideWindow
            | UiAction::Quit) => settings::dispatch(self, action),
            action @ (UiAction::ResizePanel { .. }
            | UiAction::ResizePanelBy { .. }
            | UiAction::ResetPanelSize(_)) => panels::dispatch(self, action),
        }
    }
}
