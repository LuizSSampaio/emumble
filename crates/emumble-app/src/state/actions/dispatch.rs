//! Routing of [`UiAction`] values to domain-specific action reducers.

use super::UiAction;
use super::bookmarks::dispatch as bookmarks_dispatch;
use super::chat::dispatch as chat_dispatch;
use super::image_viewer::dispatch as image_viewer_dispatch;
use super::layout::dispatch as layout_dispatch;
use super::notifications::dispatch as notifications_dispatch;
use super::panels::dispatch as panels_dispatch;
use super::settings::dispatch as settings_dispatch;
use super::stage::dispatch as stage_dispatch;
use super::tree::dispatch as tree_dispatch;
use super::wizard::dispatch as wizard_dispatch;

use crate::state::AppState;

impl AppState {
    /// Applies `action` to the pure UI state and queues any backend commands/effects.
    pub fn dispatch(&mut self, action: UiAction) -> bool {
        match action {
            action @ (UiAction::OpenSetupWizard
            | UiAction::CloseSetupWizard
            | UiAction::SetupWizardNext
            | UiAction::SetupWizardBack
            | UiAction::SetupWizardSkip
            | UiAction::SetupWizardFinish
            | UiAction::UpdateSetupWizardDraft(_)
            | UiAction::ToggleSetupWizardAudioPicker(_)
            | UiAction::SelectSetupWizardDevice { .. }
            | UiAction::ToggleSetupWizardPttCapture
            | UiAction::CompleteSetupWizardPttCapture(_)) => wizard_dispatch(self, action),
            action @ (UiAction::OpenBookmarks
            | UiAction::CloseBookmarks
            | UiAction::OpenBookmarkEditor(_)
            | UiAction::CloseBookmarkEditor
            | UiAction::SaveBookmarkEditor
            | UiAction::AddBookmarkCredential
            | UiAction::RemoveBookmarkCredential(_)
            | UiAction::ToggleBookmarkAutoConnect
            | UiAction::DeleteBookmark(_)
            | UiAction::MoveBookmark { .. }
            | UiAction::ConnectBookmark(_)
            | UiAction::ConnectBookmarkCredential { .. }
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
            | UiAction::UnlockIdentity { .. }) => bookmarks_dispatch(self, action),
            action @ (UiAction::ToggleChannelExpanded(_)
            | UiAction::SetChannelExpanded { .. }
            | UiAction::SetAllChannelsExpanded(_)
            | UiAction::SelectChannel(_)
            | UiAction::JoinChannel(_)
            | UiAction::ShowChannelInfo(_)
            | UiAction::CloseChannelInfo
            | UiAction::OpenContextMenu(_)
            | UiAction::OpenContextMenuAt { .. }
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
            | UiAction::OpenChannelEditorIn(_)
            | UiAction::RemoveChannel(_)
            | UiAction::SubmitChannelEditor
            | UiAction::ToggleChannelEditorTemporary
            | UiAction::CloseChannelEditor
            | UiAction::OpenMoveUserDialog { .. }
            | UiAction::CloseMoveUserDialog
            | UiAction::OpenBanList
            | UiAction::CloseBanList
            | UiAction::ReplaceBanList(_)
            | UiAction::RemoveBanEntry(_)) => tree_dispatch(self, action),
            action @ (UiAction::SwitchChatTab(_)
            | UiAction::MarkChatTabRead(_)
            | UiAction::ClearChatTab(_)
            | UiAction::QuoteChatMessage { .. }
            | UiAction::CopyText(_)
            | UiAction::SendChat
            | UiAction::SendChatImage { .. }
            | UiAction::SetComposer(_)
            | UiAction::ToggleEmojiPicker
            | UiAction::InsertEmoji(_)
            | UiAction::WatchStream { .. }
            | UiAction::StopWatchingStream(_)
            | UiAction::SubmitStreamPassword { .. }
            | UiAction::CopyStreamLink(_)) => chat_dispatch(self, action),
            action @ (UiAction::SetStageLayout(_)
            | UiAction::FocusStream(_)
            | UiAction::ClearFocusedStream
            | UiAction::ToggleStreamStats(_)
            | UiAction::SetStreamGain { .. }
            | UiAction::SetStreamMuted { .. }
            | UiAction::ToggleStageFullscreen
            | UiAction::BeginScreenShare
            | UiAction::OpenSharePicker
            | UiAction::CloseSharePicker
            | UiAction::ToggleSharePickerAdvanced
            | UiAction::RefreshCaptureSources
            | UiAction::SelectShareSource(_)
            | UiAction::ToggleShareSystemAudio
            | UiAction::SetSharePreset(_)
            | UiAction::SetShareEncoder(_)
            | UiAction::SetSharePassword(_)
            | UiAction::StartSharing
            | UiAction::StopSharing
            | UiAction::ToggleShareAudioMute
            | UiAction::ToggleLocalPreviewPaused
            | UiAction::SetLocalPreviewPaused(_)
            | UiAction::SetWindowFocused(_)
            | UiAction::SetWindowVisible(_)
            | UiAction::CaptureSourcesLoaded(_)) => stage_dispatch(self, action),
            action @ (UiAction::ToggleNotificationCenter
            | UiAction::CloseNotificationCenter
            | UiAction::DismissNotification(_)
            | UiAction::ClearNotifications
            | UiAction::DismissToast(_)) => notifications_dispatch(self, action),
            action @ (UiAction::OpenSettings
            | UiAction::OpenSettingsTab(_)
            | UiAction::CloseSettings
            | UiAction::SelectSettingsTab(_)
            | UiAction::SelectColorScheme(_)
            | UiAction::ClearSettingsSearch
            | UiAction::UpdateSettingsDraft(_)
            | UiAction::SaveSettings
            | UiAction::ResetSettingsDraft
            | UiAction::PreviewAppearance(_)
            | UiAction::ClearAppearancePreview(_)
            | UiAction::OpenNewColorSchemeEditor
            | UiAction::OpenColorSchemeEditor(_)
            | UiAction::CloseColorSchemeEditor
            | UiAction::SetColorSchemeEditorVariant(_)
            | UiAction::ColorSchemeEditorCopyOtherVariant
            | UiAction::ColorSchemeEditorResetVariant
            | UiAction::ColorSchemeEditorApplyPreset(_)
            | UiAction::SaveColorScheme
            | UiAction::DeleteColorScheme(_)
            | UiAction::CheckForUpdates
            | UiAction::InstallUpdate
            | UiAction::TogglePttCapture
            | UiAction::CompletePttCapture(_)
            | UiAction::StartAudioPreview
            | UiAction::StopAudioPreview
            | UiAction::RefreshAudioDevices
            | UiAction::ToggleAudioDevicePicker(_)
            | UiAction::SetSelfMute(_)
            | UiAction::SetSelfDeaf(_)
            | UiAction::ToggleSelfMute
            | UiAction::ToggleSelfDeaf
            | UiAction::Disconnect
            | UiAction::ShowWindow
            | UiAction::HideWindow
            | UiAction::Quit) => settings_dispatch(self, action),
            action @ (UiAction::ResizePanel { .. }
            | UiAction::ResizePanelBy { .. }
            | UiAction::ResetPanelSize(_)) => panels_dispatch(self, action),
            action @ UiAction::ImageViewer(_) => image_viewer_dispatch(self, action),
            action @ UiAction::Layout(_) => layout_dispatch(self, action),
        }
    }
}
