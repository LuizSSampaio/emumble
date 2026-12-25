//! Session-level Mumble control and client identity provider traits.

use std::sync::Arc;
use std::time::Instant;

use emumble_core::config::audio::AudioSettings;
use emumble_core::error::EmumbleError;
use emumble_core::events::{
    AdminUserAction, BackendCommand, ChannelCreateSpec, ChannelEditSpec, ChatTarget,
    MumbleBanEntry, MumbleServerSnapshot, VoiceLinkMetrics, VoiceTargetChannelSpec,
};
use emumble_core::ids::IdentityId;

use super::types::MumbleClient;
use crate::identity::LoadedClientIdentity;
use crate::voice::SpeakerPcmFrame;

/// Shared callback alias for resolving managed client identities by [`IdentityId`].
pub type ClientIdentityResolverFn =
    Arc<dyn Fn(&IdentityId) -> Result<Option<LoadedClientIdentity>, EmumbleError> + Send + Sync>;

/// Resolves an [`IdentityId`] into a validated [`LoadedClientIdentity`] for mutual TLS auth.
pub trait ClientIdentityProvider: Send + Sync {
    fn resolve_identity(
        &self,
        identity_id: &IdentityId,
    ) -> Result<Option<LoadedClientIdentity>, EmumbleError>;
}

impl<F> ClientIdentityProvider for F
where
    F: Fn(&IdentityId) -> Result<Option<LoadedClientIdentity>, EmumbleError> + Send + Sync,
{
    fn resolve_identity(
        &self,
        identity_id: &IdentityId,
    ) -> Result<Option<LoadedClientIdentity>, EmumbleError> {
        self(identity_id)
    }
}

impl ClientIdentityProvider for ClientIdentityResolverFn {
    fn resolve_identity(
        &self,
        identity_id: &IdentityId,
    ) -> Result<Option<LoadedClientIdentity>, EmumbleError> {
        (**self)(identity_id)
    }
}

/// Default [`ClientIdentityProvider`] that resolves no client identities (`Ok(None)`).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopClientIdentityProvider;

impl ClientIdentityProvider for NoopClientIdentityProvider {
    fn resolve_identity(
        &self,
        _identity_id: &IdentityId,
    ) -> Result<Option<LoadedClientIdentity>, EmumbleError> {
        Ok(None)
    }
}

/// Extended Mumble session & voice control trait implemented by [`crate::client::LiveMumbleClient`].
pub trait MumbleSessionControl: MumbleClient {
    fn join_channel(&self, channel_id: u32) -> Result<(), EmumbleError>;
    fn set_self_mute(&self, muted: bool) -> Result<(), EmumbleError>;
    fn set_self_deaf(&self, deaf: bool) -> Result<(), EmumbleError>;
    fn set_comment(&self, html: &str) -> Result<(), EmumbleError>;
    fn send_text_message(&self, target: &ChatTarget, html: &str) -> Result<(), EmumbleError>;
    fn request_user_stats(&self, session: u32, stats_only: bool) -> Result<(), EmumbleError>;
    fn query_user_list(&self) -> Result<(), EmumbleError>;
    fn query_ban_list(&self) -> Result<(), EmumbleError>;
    fn query_permissions(&self, channel_id: u32) -> Result<(), EmumbleError>;
    fn query_acl(&self, channel_id: u32) -> Result<(), EmumbleError>;
    fn kick_user(&self, session: u32, reason: Option<&str>) -> Result<(), EmumbleError>;
    fn ban_user(&self, session: u32, reason: Option<&str>) -> Result<(), EmumbleError>;
    fn replace_ban_list(&self, bans: &[MumbleBanEntry]) -> Result<(), EmumbleError>;
    fn admin_user(&self, session: u32, action: AdminUserAction) -> Result<(), EmumbleError>;
    fn register_self(&self) -> Result<(), EmumbleError>;
    fn create_channel(&self, spec: &ChannelCreateSpec) -> Result<(), EmumbleError>;
    fn edit_channel(&self, spec: &ChannelEditSpec) -> Result<(), EmumbleError>;
    fn remove_channel(&self, channel_id: u32) -> Result<(), EmumbleError>;
    fn update_registered_user(&self, user_id: u32, name: Option<&str>) -> Result<(), EmumbleError>;
    fn set_access_tokens(&self, tokens: Vec<String>) -> Result<(), EmumbleError>;
    fn configure_voice_target(
        &self,
        target_id: u8,
        sessions: &[u32],
        channels: &[VoiceTargetChannelSpec],
    ) -> Result<(), EmumbleError>;
    fn set_active_voice_target(&self, target_id: u8) -> Result<(), EmumbleError>;
    fn set_voice_jitter_target_ms(&self, target_ms: u16) -> Result<(), EmumbleError>;
    fn apply_audio_settings(&self, settings: &AudioSettings) -> Result<(), EmumbleError>;
    fn push_capture_pcm(&self, pcm_48khz_mono: &[f32], speaking: bool) -> Result<(), EmumbleError>;
    fn pull_playback_pcm(&self, out: &mut Vec<SpeakerPcmFrame>, now: Instant) -> Vec<(u32, bool)>;
    fn voice_metrics(&self) -> VoiceLinkMetrics;
    fn server_snapshot(&self) -> Option<MumbleServerSnapshot>;
    fn dispatch_session_command(&self, cmd: &BackendCommand) -> Result<(), EmumbleError>;
}
