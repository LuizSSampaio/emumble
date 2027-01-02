//! Typed session and voice control methods and [`MumbleSessionControl`] impl on [`LiveMumbleClient`].

use std::sync::Arc;
use std::time::Instant;

use emumble_core::config::audio::AudioSettings;
use emumble_core::error::EmumbleError;
use emumble_core::events::{
    AdminUserAction, AppEvent, BackendCommand, ChannelCreateSpec, ChannelEditSpec, ChatTarget,
    MumbleBanEntry, MumbleServerSnapshot, VoiceLinkMetrics, VoiceTargetChannelSpec,
};
use emumble_core::lock_unpoisoned;
use mumble_client_protocol::Handle;

use super::LiveMumbleClient;
use crate::session::{self, SessionError};
use crate::traits::{MumbleError, MumbleSessionControl};
use crate::voice::SpeakerPcmFrame;

impl LiveMumbleClient {
    fn with_active_handle<T>(
        &self,
        operation: &'static str,
        f: impl FnOnce(&Handle) -> Result<T, SessionError>,
    ) -> Result<T, EmumbleError> {
        let handle = {
            let guard = self.core.lock_inner();
            match guard.active_session.as_ref() {
                Some(session) if session.handle.is_connected() => session.handle.clone(),
                _ => {
                    return Err(MumbleError::InvalidState {
                        operation,
                        phase: guard.state.phase,
                    }
                    .into());
                }
            }
        };
        f(&handle).map_err(EmumbleError::from)
    }

    pub fn join_channel(&self, channel_id: u32) -> Result<(), EmumbleError> {
        self.with_active_handle("join_channel", |h| session::join_channel(h, channel_id))
    }

    pub fn set_self_mute(&self, muted: bool) -> Result<(), EmumbleError> {
        self.with_active_handle("set_self_mute", |h| session::set_self_mute(h, muted))?;
        self.core.voice_pipeline.set_self_mute(muted);
        Ok(())
    }

    pub fn set_self_deaf(&self, deaf: bool) -> Result<(), EmumbleError> {
        self.with_active_handle("set_self_deaf", |h| session::set_self_deaf(h, deaf))?;
        self.core.voice_pipeline.set_self_deaf(deaf);
        self.core.voice_pipeline.set_self_mute(deaf);
        Ok(())
    }

    pub fn set_comment(&self, html: &str) -> Result<(), EmumbleError> {
        self.with_active_handle("set_comment", |h| session::set_comment(h, html))
    }

    pub fn send_text_message(&self, target: &ChatTarget, html: &str) -> Result<(), EmumbleError> {
        self.with_active_handle("send_text_message", |h| session::send_text(h, target, html))
    }

    pub fn request_user_stats(&self, session: u32, stats_only: bool) -> Result<(), EmumbleError> {
        self.with_active_handle("request_user_stats", |h| {
            session::request_user_stats(h, session, stats_only)
        })
    }

    pub fn query_user_list(&self) -> Result<(), EmumbleError> {
        self.with_active_handle("query_user_list", session::query_user_list)
    }

    pub fn query_ban_list(&self) -> Result<(), EmumbleError> {
        self.with_active_handle("query_ban_list", session::query_ban_list)
    }

    pub fn query_permissions(&self, channel_id: u32) -> Result<(), EmumbleError> {
        self.with_active_handle("query_permissions", |h| {
            session::query_permissions(h, channel_id)
        })
    }

    pub fn query_acl(&self, channel_id: u32) -> Result<(), EmumbleError> {
        self.with_active_handle("query_acl", |h| session::query_acl(h, channel_id))
    }

    pub fn kick_user(&self, session: u32, reason: Option<&str>) -> Result<(), EmumbleError> {
        self.with_active_handle("kick_user", |h| session::kick_user(h, session, reason))
    }

    pub fn ban_user(&self, session: u32, reason: Option<&str>) -> Result<(), EmumbleError> {
        self.with_active_handle("ban_user", |h| session::ban_user(h, session, reason))
    }

    pub fn replace_ban_list(&self, bans: &[MumbleBanEntry]) -> Result<(), EmumbleError> {
        self.with_active_handle("replace_ban_list", |h| session::replace_ban_list(h, bans))
    }

    pub fn admin_user(&self, session: u32, action: AdminUserAction) -> Result<(), EmumbleError> {
        self.with_active_handle("admin_user", |h| {
            session::apply_admin_user_action(h, session, action)
        })
    }

    pub fn register_self(&self) -> Result<(), EmumbleError> {
        self.with_active_handle("register_self", session::register_self)
    }

    pub fn create_channel(&self, spec: &ChannelCreateSpec) -> Result<(), EmumbleError> {
        self.with_active_handle("create_channel", |h| session::create_channel(h, spec))
    }

    pub fn edit_channel(&self, spec: &ChannelEditSpec) -> Result<(), EmumbleError> {
        self.with_active_handle("edit_channel", |h| session::edit_channel(h, spec))
    }

    pub fn remove_channel(&self, channel_id: u32) -> Result<(), EmumbleError> {
        self.with_active_handle("remove_channel", |h| session::remove_channel(h, channel_id))
    }

    pub fn update_registered_user(
        &self,
        user_id: u32,
        name: Option<&str>,
    ) -> Result<(), EmumbleError> {
        self.with_active_handle("update_registered_user", |h| {
            session::update_registered_user(h, user_id, name)
        })
    }

    pub fn set_access_tokens(&self, tokens: Vec<String>) -> Result<(), EmumbleError> {
        self.with_active_handle("set_access_tokens", |h| {
            session::set_access_tokens(h, tokens)
        })
    }

    pub fn configure_voice_target(
        &self,
        target_id: u8,
        sessions: &[u32],
        channels: &[VoiceTargetChannelSpec],
    ) -> Result<(), EmumbleError> {
        self.with_active_handle("configure_voice_target", |h| {
            session::send_voice_target(h, target_id, sessions, channels)
        })
    }

    pub fn set_active_voice_target(&self, target_id: u8) -> Result<(), EmumbleError> {
        self.core.voice_pipeline.set_active_target(target_id);
        Ok(())
    }

    pub fn set_voice_jitter_target_ms(&self, target_ms: u16) -> Result<(), EmumbleError> {
        self.core.voice_pipeline.set_jitter_target_ms(target_ms);
        lock_unpoisoned(&self.core.config).jitter_target_ms = target_ms;
        Ok(())
    }

    pub fn apply_audio_settings(&self, settings: &AudioSettings) -> Result<(), EmumbleError> {
        self.core
            .voice_pipeline
            .apply_audio_settings(settings)
            .map_err(EmumbleError::from)?;
        lock_unpoisoned(&self.core.config).audio_settings = settings.clone();
        Ok(())
    }

    pub fn push_capture_pcm(
        &self,
        pcm_48khz_mono: &[f32],
        speaking: bool,
    ) -> Result<(), EmumbleError> {
        self.core
            .voice_pipeline
            .push_capture_pcm(pcm_48khz_mono, speaking)
            .map_err(EmumbleError::from)
    }

    pub fn pull_playback_pcm(
        &self,
        out: &mut Vec<SpeakerPcmFrame>,
        now: Instant,
    ) -> Vec<(u32, bool)> {
        let transitions = self.core.voice_pipeline.pull_playback_pcm(out, now);
        for &(session, speaking) in &transitions {
            self.core
                .emit(AppEvent::SpeakerVoiceState { session, speaking });
        }
        transitions
    }

    pub fn voice_metrics(&self) -> VoiceLinkMetrics {
        self.core.voice_pipeline.metrics()
    }

    pub fn server_snapshot(&self) -> Option<MumbleServerSnapshot> {
        let translator = {
            let guard = self.core.lock_inner();
            guard
                .active_session
                .as_ref()
                .map(|s| Arc::clone(&s.translator))
        }?;
        Some(lock_unpoisoned(&translator).mirror().snapshot())
    }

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
