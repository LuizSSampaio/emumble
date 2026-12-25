//! `BackendCommand` dispatcher and [`MumbleSessionControl`] trait impl for [`LiveMumbleClient`].

use std::time::Instant;

use emumble_core::config::audio::AudioSettings;
use emumble_core::error::EmumbleError;
use emumble_core::events::{
    AdminUserAction, BackendCommand, ChannelCreateSpec, ChannelEditSpec, ChatTarget,
    MumbleBanEntry, MumbleServerSnapshot, VoiceLinkMetrics, VoiceTargetChannelSpec,
};

use super::live::LiveMumbleClient;
use crate::traits::{MumbleError, MumbleSessionControl};
use crate::voice::SpeakerPcmFrame;

impl LiveMumbleClient {
    /// Dispatches any synchronous session or voice [`BackendCommand`].
    pub fn dispatch_session_command(&self, cmd: &BackendCommand) -> Result<(), EmumbleError> {
        match cmd {
            BackendCommand::JoinChannel { channel_id } => self.join_channel(*channel_id),
            BackendCommand::SetSelfMute(muted) => self.set_self_mute(*muted),
            BackendCommand::SetSelfDeaf(deaf) => self.set_self_deaf(*deaf),
            BackendCommand::SetComment { html } => self.set_comment(html),
            BackendCommand::SendTextMessage { target, html } => {
                self.send_text_message(target, html)
            }
            BackendCommand::RequestUserStats {
                session,
                stats_only,
            } => self.request_user_stats(*session, *stats_only),
            BackendCommand::QueryUserList => self.query_user_list(),
            BackendCommand::QueryBanList => self.query_ban_list(),
            BackendCommand::QueryPermissions { channel_id } => self.query_permissions(*channel_id),
            BackendCommand::QueryAcl { channel_id } => self.query_acl(*channel_id),
            BackendCommand::KickUser { session, reason } => {
                self.kick_user(*session, reason.as_deref())
            }
            BackendCommand::BanUser { session, reason } => {
                self.ban_user(*session, reason.as_deref())
            }
            BackendCommand::ReplaceBanList { bans } => self.replace_ban_list(bans),
            BackendCommand::AdminUser { session, action } => self.admin_user(*session, *action),
            BackendCommand::RegisterSelf => self.register_self(),
            BackendCommand::CreateChannel(spec) => self.create_channel(spec),
            BackendCommand::EditChannel(spec) => self.edit_channel(spec),
            BackendCommand::RemoveChannel { channel_id } => self.remove_channel(*channel_id),
            BackendCommand::UpdateRegisteredUser { user_id, name } => {
                self.update_registered_user(*user_id, name.as_deref())
            }
            BackendCommand::SetAccessTokens { tokens } => self.set_access_tokens(tokens.clone()),
            BackendCommand::ConfigureVoiceTarget {
                target_id,
                sessions,
                channels,
            } => self.configure_voice_target(*target_id, sessions, channels),
            BackendCommand::SetActiveVoiceTarget(id) => self.set_active_voice_target(*id),
            BackendCommand::SetVoiceJitterTargetMs(ms) => self.set_voice_jitter_target_ms(*ms),
            other => Err(MumbleError::InvalidRequest(format!(
                "command {other:?} is not a synchronous session command"
            ))
            .into()),
        }
    }
}

impl MumbleSessionControl for LiveMumbleClient {
    fn join_channel(&self, channel_id: u32) -> Result<(), EmumbleError> {
        LiveMumbleClient::join_channel(self, channel_id)
    }
    fn set_self_mute(&self, muted: bool) -> Result<(), EmumbleError> {
        LiveMumbleClient::set_self_mute(self, muted)
    }
    fn set_self_deaf(&self, deaf: bool) -> Result<(), EmumbleError> {
        LiveMumbleClient::set_self_deaf(self, deaf)
    }
    fn set_comment(&self, html: &str) -> Result<(), EmumbleError> {
        LiveMumbleClient::set_comment(self, html)
    }
    fn send_text_message(&self, target: &ChatTarget, html: &str) -> Result<(), EmumbleError> {
        LiveMumbleClient::send_text_message(self, target, html)
    }
    fn request_user_stats(&self, session: u32, stats_only: bool) -> Result<(), EmumbleError> {
        LiveMumbleClient::request_user_stats(self, session, stats_only)
    }
    fn query_user_list(&self) -> Result<(), EmumbleError> {
        LiveMumbleClient::query_user_list(self)
    }
    fn query_ban_list(&self) -> Result<(), EmumbleError> {
        LiveMumbleClient::query_ban_list(self)
    }
    fn query_permissions(&self, channel_id: u32) -> Result<(), EmumbleError> {
        LiveMumbleClient::query_permissions(self, channel_id)
    }
    fn query_acl(&self, channel_id: u32) -> Result<(), EmumbleError> {
        LiveMumbleClient::query_acl(self, channel_id)
    }
    fn kick_user(&self, session: u32, reason: Option<&str>) -> Result<(), EmumbleError> {
        LiveMumbleClient::kick_user(self, session, reason)
    }
    fn ban_user(&self, session: u32, reason: Option<&str>) -> Result<(), EmumbleError> {
        LiveMumbleClient::ban_user(self, session, reason)
    }
    fn replace_ban_list(&self, bans: &[MumbleBanEntry]) -> Result<(), EmumbleError> {
        LiveMumbleClient::replace_ban_list(self, bans)
    }
    fn admin_user(&self, session: u32, action: AdminUserAction) -> Result<(), EmumbleError> {
        LiveMumbleClient::admin_user(self, session, action)
    }
    fn register_self(&self) -> Result<(), EmumbleError> {
        LiveMumbleClient::register_self(self)
    }
    fn create_channel(&self, spec: &ChannelCreateSpec) -> Result<(), EmumbleError> {
        LiveMumbleClient::create_channel(self, spec)
    }
    fn edit_channel(&self, spec: &ChannelEditSpec) -> Result<(), EmumbleError> {
        LiveMumbleClient::edit_channel(self, spec)
    }
    fn remove_channel(&self, channel_id: u32) -> Result<(), EmumbleError> {
        LiveMumbleClient::remove_channel(self, channel_id)
    }
    fn update_registered_user(&self, user_id: u32, name: Option<&str>) -> Result<(), EmumbleError> {
        LiveMumbleClient::update_registered_user(self, user_id, name)
    }
    fn set_access_tokens(&self, tokens: Vec<String>) -> Result<(), EmumbleError> {
        LiveMumbleClient::set_access_tokens(self, tokens)
    }
    fn configure_voice_target(
        &self,
        target_id: u8,
        sessions: &[u32],
        channels: &[VoiceTargetChannelSpec],
    ) -> Result<(), EmumbleError> {
        LiveMumbleClient::configure_voice_target(self, target_id, sessions, channels)
    }
    fn set_active_voice_target(&self, target_id: u8) -> Result<(), EmumbleError> {
        LiveMumbleClient::set_active_voice_target(self, target_id)
    }
    fn set_voice_jitter_target_ms(&self, target_ms: u16) -> Result<(), EmumbleError> {
        LiveMumbleClient::set_voice_jitter_target_ms(self, target_ms)
    }
    fn apply_audio_settings(&self, settings: &AudioSettings) -> Result<(), EmumbleError> {
        LiveMumbleClient::apply_audio_settings(self, settings)
    }
    fn push_capture_pcm(&self, pcm_48khz_mono: &[f32], speaking: bool) -> Result<(), EmumbleError> {
        LiveMumbleClient::push_capture_pcm(self, pcm_48khz_mono, speaking)
    }
    fn pull_playback_pcm(&self, out: &mut Vec<SpeakerPcmFrame>, now: Instant) -> Vec<(u32, bool)> {
        LiveMumbleClient::pull_playback_pcm(self, out, now)
    }
    fn voice_metrics(&self) -> VoiceLinkMetrics {
        LiveMumbleClient::voice_metrics(self)
    }
    fn server_snapshot(&self) -> Option<MumbleServerSnapshot> {
        LiveMumbleClient::server_snapshot(self)
    }
    fn dispatch_session_command(&self, cmd: &BackendCommand) -> Result<(), EmumbleError> {
        LiveMumbleClient::dispatch_session_command(self, cmd)
    }
}
