use std::fmt;

use super::commands::BackendCommand;

impl fmt::Debug for BackendCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect {
                bookmark_id,
                endpoint,
                username,
                password,
                identity_id,
            } => {
                let redacted_password = password.as_ref().map(|_| "[REDACTED]");
                f.debug_struct("Connect")
                    .field("bookmark_id", bookmark_id)
                    .field("endpoint", endpoint)
                    .field("username", username)
                    .field("password", &redacted_password)
                    .field("identity_id", identity_id)
                    .finish()
            }
            Self::Disconnect => f.write_str("Disconnect"),
            Self::TofuDecision {
                endpoint,
                sha256_hex,
                remember,
                accept,
            } => f
                .debug_struct("TofuDecision")
                .field("endpoint", endpoint)
                .field("sha256_hex", sha256_hex)
                .field("remember", remember)
                .field("accept", accept)
                .finish(),
            Self::Shutdown => f.write_str("Shutdown"),
            Self::PingServer { endpoint } => f
                .debug_struct("PingServer")
                .field("endpoint", endpoint)
                .finish(),
            Self::JoinChannel { channel_id } => f
                .debug_struct("JoinChannel")
                .field("channel_id", channel_id)
                .finish(),
            Self::SetSelfMute(muted) => f.debug_tuple("SetSelfMute").field(muted).finish(),
            Self::SetSelfDeaf(deaf) => f.debug_tuple("SetSelfDeaf").field(deaf).finish(),
            Self::SetComment { html } => f.debug_struct("SetComment").field("html", html).finish(),
            Self::SendTextMessage { target, html } => f
                .debug_struct("SendTextMessage")
                .field("target", target)
                .field("html", html)
                .finish(),
            Self::RequestUserStats {
                session,
                stats_only,
            } => f
                .debug_struct("RequestUserStats")
                .field("session", session)
                .field("stats_only", stats_only)
                .finish(),
            Self::QueryUserList => f.write_str("QueryUserList"),
            Self::QueryBanList => f.write_str("QueryBanList"),
            Self::QueryPermissions { channel_id } => f
                .debug_struct("QueryPermissions")
                .field("channel_id", channel_id)
                .finish(),
            Self::QueryAcl { channel_id } => f
                .debug_struct("QueryAcl")
                .field("channel_id", channel_id)
                .finish(),
            Self::KickUser { session, reason } => f
                .debug_struct("KickUser")
                .field("session", session)
                .field("reason", reason)
                .finish(),
            Self::BanUser { session, reason } => f
                .debug_struct("BanUser")
                .field("session", session)
                .field("reason", reason)
                .finish(),
            Self::ReplaceBanList { bans } => f
                .debug_struct("ReplaceBanList")
                .field("bans", bans)
                .finish(),
            Self::AdminUser { session, action } => f
                .debug_struct("AdminUser")
                .field("session", session)
                .field("action", action)
                .finish(),
            Self::RegisterSelf => f.write_str("RegisterSelf"),
            Self::CreateChannel(spec) => f.debug_tuple("CreateChannel").field(spec).finish(),
            Self::EditChannel(spec) => f.debug_tuple("EditChannel").field(spec).finish(),
            Self::RemoveChannel { channel_id } => f
                .debug_struct("RemoveChannel")
                .field("channel_id", channel_id)
                .finish(),
            Self::UpdateRegisteredUser { user_id, name } => f
                .debug_struct("UpdateRegisteredUser")
                .field("user_id", user_id)
                .field("name", name)
                .finish(),
            Self::SetAccessTokens { tokens } => f
                .debug_struct("SetAccessTokens")
                .field("tokens_len", &tokens.len())
                .field("tokens", &"[REDACTED]")
                .finish(),
            Self::ConfigureVoiceTarget {
                target_id,
                sessions,
                channels,
            } => f
                .debug_struct("ConfigureVoiceTarget")
                .field("target_id", target_id)
                .field("sessions", sessions)
                .field("channels", channels)
                .finish(),
            Self::SetActiveVoiceTarget(id) => {
                f.debug_tuple("SetActiveVoiceTarget").field(id).finish()
            }
            Self::SetVoiceJitterTargetMs(ms) => {
                f.debug_tuple("SetVoiceJitterTargetMs").field(ms).finish()
            }
            Self::GenerateClientIdentity {
                label,
                common_name,
                algorithm,
                passphrase,
            } => {
                let redacted_pass = passphrase.as_ref().map(|_| "[REDACTED]");
                f.debug_struct("GenerateClientIdentity")
                    .field("label", label)
                    .field("common_name", common_name)
                    .field("algorithm", algorithm)
                    .field("passphrase", &redacted_pass)
                    .finish()
            }
            Self::ImportClientIdentity {
                label,
                format,
                bytes,
                passphrase,
            } => {
                let redacted_pass = passphrase.as_ref().map(|_| "[REDACTED]");
                f.debug_struct("ImportClientIdentity")
                    .field("label", label)
                    .field("format", format)
                    .field("bytes_len", &bytes.len())
                    .field("bytes", &"[REDACTED]")
                    .field("passphrase", &redacted_pass)
                    .finish()
            }
            Self::ExportClientIdentity {
                id,
                format,
                passphrase,
            } => {
                let redacted_pass = passphrase.as_ref().map(|_| "[REDACTED]");
                f.debug_struct("ExportClientIdentity")
                    .field("id", id)
                    .field("format", format)
                    .field("passphrase", &redacted_pass)
                    .finish()
            }
            Self::UnlockClientIdentity { id, .. } => f
                .debug_struct("UnlockClientIdentity")
                .field("id", id)
                .field("passphrase", &"[REDACTED]")
                .finish(),
            Self::RefreshAudioDevices => f.write_str("RefreshAudioDevices"),
            Self::ApplyAudioSettings(settings) => {
                f.debug_tuple("ApplyAudioSettings").field(settings).finish()
            }
            Self::SetMasterOutputGainMillis(millis) => f
                .debug_tuple("SetMasterOutputGainMillis")
                .field(millis)
                .finish(),
            Self::SetParticipantGainMillis { user, gain_millis } => f
                .debug_struct("SetParticipantGainMillis")
                .field("user", user)
                .field("gain_millis", gain_millis)
                .finish(),
            Self::SetParticipantMuted { user, muted } => f
                .debug_struct("SetParticipantMuted")
                .field("user", user)
                .field("muted", muted)
                .finish(),
            Self::SetPttActive(active) => f.debug_tuple("SetPttActive").field(active).finish(),
            Self::StartAudioPreview => f.write_str("StartAudioPreview"),
            Self::StopAudioPreview => f.write_str("StopAudioPreview"),
            Self::StartScreenShare(dto) => f.debug_tuple("StartScreenShare").field(dto).finish(),
            Self::StopScreenShare => f.write_str("StopScreenShare"),
            Self::SetLocalSharePreviewPaused(paused) => f
                .debug_tuple("SetLocalSharePreviewPaused")
                .field(paused)
                .finish(),
            Self::SubscribeVdoStream(args) => {
                f.debug_tuple("SubscribeVdoStream").field(args).finish()
            }
            Self::UnsubscribeVdoStream { stream_id } => f
                .debug_struct("UnsubscribeVdoStream")
                .field("stream_id", stream_id)
                .finish(),
            Self::SetVdoStreamGainMillis {
                stream_id,
                gain_millis,
            } => f
                .debug_struct("SetVdoStreamGainMillis")
                .field("stream_id", stream_id)
                .field("gain_millis", gain_millis)
                .finish(),
            Self::SetVdoStreamMuted { stream_id, muted } => f
                .debug_struct("SetVdoStreamMuted")
                .field("stream_id", stream_id)
                .field("muted", muted)
                .finish(),
            Self::AddBookmark(b) => f.debug_tuple("AddBookmark").field(b).finish(),
            Self::UpdateBookmark(b) => f.debug_tuple("UpdateBookmark").field(b).finish(),
            Self::RemoveBookmark { id } => {
                f.debug_struct("RemoveBookmark").field("id", id).finish()
            }
            Self::ReorderBookmarks { ordered_ids } => f
                .debug_struct("ReorderBookmarks")
                .field("ordered_ids", ordered_ids)
                .finish(),
            Self::ApplySettings(settings) => {
                f.debug_tuple("ApplySettings").field(settings).finish()
            }
            Self::ApplyVdoSettings(settings) => {
                f.debug_tuple("ApplyVdoSettings").field(settings).finish()
            }
            Self::ApplyUiSettings(settings) => {
                f.debug_tuple("ApplyUiSettings").field(settings).finish()
            }
            Self::SaveColorScheme(scheme) => {
                f.debug_tuple("SaveColorScheme").field(scheme).finish()
            }
            Self::DeleteColorScheme { id } => {
                f.debug_struct("DeleteColorScheme").field("id", id).finish()
            }
            Self::RefreshCaptureSources => f.write_str("RefreshCaptureSources"),
            Self::CheckForUpdates { auto_install } => f
                .debug_struct("CheckForUpdates")
                .field("auto_install", auto_install)
                .finish(),
            Self::InstallUpdate => f.write_str("InstallUpdate"),
            Self::RemoveClientIdentity { id } => f
                .debug_struct("RemoveClientIdentity")
                .field("id", id)
                .finish(),
        }
    }
}
