//! Typed session and voice control methods on [`LiveMumbleClient`].

use std::time::Instant;

use emumble_core::config::audio::AudioSettings;
use emumble_core::error::EmumbleError;
use emumble_core::events::{
    AdminUserAction, AppEvent, ChannelCreateSpec, ChannelEditSpec, ChatTarget, MumbleBanEntry,
    MumbleServerSnapshot, VoiceLinkMetrics, VoiceTargetChannelSpec,
};
use mumble_client_protocol::Handle;

use super::live::LiveMumbleClient;
use crate::session;
use crate::traits::MumbleError;
use crate::voice::SpeakerPcmFrame;

impl LiveMumbleClient {
    fn active_handle(&self, operation: &'static str) -> Result<Handle, EmumbleError> {
        let guard = self.core.lock_inner();
        match guard.active_session.as_ref() {
            Some(session) if session.handle.is_connected() => Ok(session.handle.clone()),
            _ => Err(MumbleError::InvalidState {
                operation,
                phase: guard.state.phase,
            }
            .into()),
        }
    }

    pub fn join_channel(&self, channel_id: u32) -> Result<(), EmumbleError> {
        let handle = self.active_handle("join_channel")?;
        session::join_channel(&handle, channel_id).map_err(EmumbleError::from)
    }

    pub fn set_self_mute(&self, muted: bool) -> Result<(), EmumbleError> {
        let handle = self.active_handle("set_self_mute")?;
        session::set_self_mute(&handle, muted)?;
        self.core.voice_pipeline.set_self_mute(muted);
        Ok(())
    }

    pub fn set_self_deaf(&self, deaf: bool) -> Result<(), EmumbleError> {
        let handle = self.active_handle("set_self_deaf")?;
        session::set_self_deaf(&handle, deaf)?;
        self.core.voice_pipeline.set_self_deaf(deaf);
        self.core.voice_pipeline.set_self_mute(deaf);
        Ok(())
    }

    pub fn set_comment(&self, html: &str) -> Result<(), EmumbleError> {
        let handle = self.active_handle("set_comment")?;
        session::set_comment(&handle, html).map_err(EmumbleError::from)
    }

    pub fn send_text_message(&self, target: &ChatTarget, html: &str) -> Result<(), EmumbleError> {
        let handle = self.active_handle("send_text_message")?;
        session::send_text(&handle, target, html).map_err(EmumbleError::from)
    }

    pub fn request_user_stats(&self, session: u32, stats_only: bool) -> Result<(), EmumbleError> {
        let handle = self.active_handle("request_user_stats")?;
        session::request_user_stats(&handle, session, stats_only).map_err(EmumbleError::from)
    }

    pub fn query_user_list(&self) -> Result<(), EmumbleError> {
        let handle = self.active_handle("query_user_list")?;
        session::query_user_list(&handle).map_err(EmumbleError::from)
    }

    pub fn query_ban_list(&self) -> Result<(), EmumbleError> {
        let handle = self.active_handle("query_ban_list")?;
        session::query_ban_list(&handle).map_err(EmumbleError::from)
    }

    pub fn query_permissions(&self, channel_id: u32) -> Result<(), EmumbleError> {
        let handle = self.active_handle("query_permissions")?;
        session::query_permissions(&handle, channel_id).map_err(EmumbleError::from)
    }

    pub(super) fn query_acl_inner(&self, channel_id: u32) -> Result<(), EmumbleError> {
        let handle = self.active_handle("query_acl")?;
        session::query_acl(&handle, channel_id).map_err(EmumbleError::from)
    }

    pub fn query_acl(&self, channel_id: u32) -> Result<(), EmumbleError> {
        self.query_acl_inner(channel_id)
    }

    pub fn kick_user(&self, session: u32, reason: Option<&str>) -> Result<(), EmumbleError> {
        let handle = self.active_handle("kick_user")?;
        session::kick_user(&handle, session, reason).map_err(EmumbleError::from)
    }

    pub fn ban_user(&self, session: u32, reason: Option<&str>) -> Result<(), EmumbleError> {
        let handle = self.active_handle("ban_user")?;
        session::ban_user(&handle, session, reason).map_err(EmumbleError::from)
    }

    pub fn replace_ban_list(&self, bans: &[MumbleBanEntry]) -> Result<(), EmumbleError> {
        let handle = self.active_handle("replace_ban_list")?;
        session::replace_ban_list(&handle, bans).map_err(EmumbleError::from)
    }

    pub fn admin_user(&self, session: u32, action: AdminUserAction) -> Result<(), EmumbleError> {
        let handle = self.active_handle("admin_user")?;
        session::apply_admin_user_action(&handle, session, action).map_err(EmumbleError::from)
    }

    pub fn register_self(&self) -> Result<(), EmumbleError> {
        let handle = self.active_handle("register_self")?;
        session::register_self(&handle).map_err(EmumbleError::from)
    }

    pub fn create_channel(&self, spec: &ChannelCreateSpec) -> Result<(), EmumbleError> {
        let handle = self.active_handle("create_channel")?;
        session::create_channel(&handle, spec).map_err(EmumbleError::from)
    }

    pub fn edit_channel(&self, spec: &ChannelEditSpec) -> Result<(), EmumbleError> {
        let handle = self.active_handle("edit_channel")?;
        session::edit_channel(&handle, spec).map_err(EmumbleError::from)
    }

    pub fn remove_channel(&self, channel_id: u32) -> Result<(), EmumbleError> {
        let handle = self.active_handle("remove_channel")?;
        session::remove_channel(&handle, channel_id).map_err(EmumbleError::from)
    }

    pub fn update_registered_user(
        &self,
        user_id: u32,
        name: Option<&str>,
    ) -> Result<(), EmumbleError> {
        let handle = self.active_handle("update_registered_user")?;
        session::update_registered_user(&handle, user_id, name).map_err(EmumbleError::from)
    }

    pub fn set_access_tokens(&self, tokens: Vec<String>) -> Result<(), EmumbleError> {
        let handle = self.active_handle("set_access_tokens")?;
        session::set_access_tokens(&handle, tokens).map_err(EmumbleError::from)
    }

    pub fn configure_voice_target(
        &self,
        target_id: u8,
        sessions: &[u32],
        channels: &[VoiceTargetChannelSpec],
    ) -> Result<(), EmumbleError> {
        let handle = self.active_handle("configure_voice_target")?;
        session::send_voice_target(&handle, target_id, sessions, channels)
            .map_err(EmumbleError::from)
    }

    pub fn set_active_voice_target(&self, target_id: u8) -> Result<(), EmumbleError> {
        self.core.voice_pipeline.set_active_target(target_id);
        Ok(())
    }

    pub fn set_voice_jitter_target_ms(&self, target_ms: u16) -> Result<(), EmumbleError> {
        self.core.voice_pipeline.set_jitter_target_ms(target_ms);
        self.core
            .config
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .jitter_target_ms = target_ms;
        Ok(())
    }

    pub fn apply_audio_settings(&self, settings: &AudioSettings) -> Result<(), EmumbleError> {
        self.core
            .voice_pipeline
            .apply_audio_settings(settings)
            .map_err(EmumbleError::from)?;
        self.core
            .config
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .audio_settings = settings.clone();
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
                .map(|s| std::sync::Arc::clone(&s.translator))
        }?;
        let guard = translator.lock().unwrap_or_else(|p| p.into_inner());
        Some(guard.mirror().snapshot())
    }
}
