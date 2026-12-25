//! [`LiveMumbleClient`] constructors, accessors, and [`MumbleClient`] implementation.

use std::collections::HashSet;
use std::fmt;
use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, ConnectionPhase, UiWaker};
use emumble_core::ids::ServerEndpointKey;
use tokio::sync::mpsc;

use super::config::{ClientInner, LiveClientCore, LiveMumbleConfig};
use crate::tls::tofu::TofuTrustStore;
use crate::traits::{
    BoxFuture, ClientIdentityProvider, ClientIdentityResolverFn, MumbleClient, MumbleClientState,
    MumbleConnectRequest, ServerPingInfo, TofuResolution,
};
use crate::voice::{LiveVoicePipeline, VoiceError, VoicePipelineConfig};

/// Live asynchronous Mumble client uniting TLS/TOFU, state sync, and OCB2/Opus voice transport.
pub struct LiveMumbleClient {
    pub(super) core: Arc<LiveClientCore>,
}

impl fmt::Debug for LiveMumbleClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.core.lock_inner().state.clone();
        f.debug_struct("LiveMumbleClient")
            .field("state", &state)
            .field("voice_pipeline", &self.core.voice_pipeline)
            .finish_non_exhaustive()
    }
}

impl Drop for LiveMumbleClient {
    fn drop(&mut self) {
        self.core.cancel_all_sync();
    }
}

impl LiveMumbleClient {
    /// Creates a new [`LiveMumbleClient`] with injected TOFU store, identity provider,
    /// unbounded event sink, UI waker, and configuration.
    pub fn new(
        tofu_store: Arc<dyn TofuTrustStore>,
        identity_provider: Arc<dyn ClientIdentityProvider>,
        event_tx: mpsc::UnboundedSender<AppEvent>,
        waker: Arc<dyn UiWaker>,
        config: LiveMumbleConfig,
    ) -> Result<Self, VoiceError> {
        config
            .audio_settings
            .validate()
            .map_err(|e| VoiceError::InvalidConfig(e.to_string()))?;
        let mut voice_cfg = VoicePipelineConfig::from_audio_settings(&config.audio_settings, None);
        voice_cfg.jitter_target_ms = config.jitter_target_ms;
        let voice_pipeline = Arc::new(LiveVoicePipeline::new(voice_cfg)?);
        Ok(Self {
            core: Arc::new(LiveClientCore {
                inner: Mutex::new(ClientInner::default()),
                config: Mutex::new(config),
                tofu_store,
                session_pins: Arc::new(Mutex::new(HashSet::new())),
                identity_provider,
                voice_pipeline,
                event_tx,
                waker,
            }),
        })
    }

    /// Convenience constructor accepting an identity resolver callback directly.
    pub fn with_identity_callback(
        tofu_store: Arc<dyn TofuTrustStore>,
        identity_fn: ClientIdentityResolverFn,
        event_tx: mpsc::UnboundedSender<AppEvent>,
        waker: Arc<dyn UiWaker>,
        config: LiveMumbleConfig,
    ) -> Result<Self, VoiceError> {
        Self::new(tofu_store, Arc::new(identity_fn), event_tx, waker, config)
    }

    /// Returns a handle to the underlying [`LiveVoicePipeline`].
    pub fn voice_pipeline(&self) -> &Arc<LiveVoicePipeline> {
        &self.core.voice_pipeline
    }

    /// Returns the number of `SuggestConfig` frames observed by the current session's packet tap.
    pub fn suggest_config_frames_seen(&self) -> u64 {
        let guard = self.core.lock_inner();
        guard
            .active_session
            .as_ref()
            .map_or(0, |s| s.packet_tap.suggest_config_frames_seen())
    }

    /// Cancels any active session or reconnect backoff and transitions to `Disconnected`.
    pub async fn shutdown(&self) -> Result<(), EmumbleError> {
        self.disconnect().await
    }
}

impl MumbleClient for LiveMumbleClient {
    fn state(&self) -> MumbleClientState {
        self.core.lock_inner().state.clone()
    }

    fn phase(&self) -> ConnectionPhase {
        self.core.lock_inner().state.phase
    }

    fn connect(&self, request: MumbleConnectRequest) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move { self.core.connect_fresh(request).await })
    }

    fn disconnect(&self) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move { self.core.disconnect_active().await })
    }

    fn resolve_tofu(&self, decision: TofuResolution) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move { self.core.resolve_tofu_decision(decision).await })
    }

    fn ping_server(
        &self,
        endpoint: ServerEndpointKey,
    ) -> BoxFuture<'_, Result<ServerPingInfo, EmumbleError>> {
        Box::pin(async move {
            let timeout = self.core.config_snapshot().ping_timeout;
            crate::query::ping_server_udp(&endpoint, timeout)
                .await
                .map_err(EmumbleError::from)
        })
    }
}
