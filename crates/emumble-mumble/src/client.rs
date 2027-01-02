//! Live Mumble client coordinator, configuration, cancellation, and `MumbleClient` impl.

mod commands;
mod lifecycle;
#[cfg(test)]
mod tests;
mod tofu;
mod voice_bridge;

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use emumble_core::config::audio::AudioSettings;
use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, ConnectionPhase, NoticeLevel, UiWaker};
use emumble_core::ids::ServerEndpointKey;
use emumble_core::lock_unpoisoned;
use mumble_client_protocol::Handle;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;

use crate::session::{EventTranslator, SessionPacketTap};
use crate::tls::tofu::{SessionPinSet, TofuTrustStore};
use crate::traits::{
    BoxFuture, ClientIdentityProvider, ClientIdentityResolverFn, MumbleClient, MumbleClientState,
    MumbleConnectRequest, ServerPingInfo, TofuResolution,
};
use crate::voice::{DEFAULT_JITTER_LATENCY_MS, LiveVoicePipeline, VoiceError, VoicePipelineConfig};

/// Configuration for [`LiveMumbleClient`] timeouts, reconnect backoff, and voice pipeline.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveMumbleConfig {
    pub connect_timeout: Duration,
    pub ping_timeout: Duration,
    pub metrics_interval: Duration,
    pub reconnect_backoff: Vec<Duration>,
    pub audio_settings: AudioSettings,
    pub jitter_target_ms: u16,
}

impl Default for LiveMumbleConfig {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(15),
            ping_timeout: Duration::from_secs(3),
            metrics_interval: Duration::from_secs(1),
            reconnect_backoff: vec![
                Duration::from_secs(1),
                Duration::from_secs(2),
                Duration::from_secs(4),
                Duration::from_secs(8),
                Duration::from_secs(16),
            ],
            audio_settings: AudioSettings::default(),
            jitter_target_ms: DEFAULT_JITTER_LATENCY_MS,
        }
    }
}

/// Race-free cancellation signal backed by an [`AtomicBool`] and [`tokio::sync::Notify`].
#[derive(Debug, Default)]
pub(super) struct CancelSignal {
    cancelled: AtomicBool,
    notify: Notify,
}

impl CancelSignal {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }

    pub(super) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub(super) async fn wait(&self) {
        loop {
            let fut = self.notify.notified();
            tokio::pin!(fut);
            fut.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            fut.await;
            if self.is_cancelled() {
                return;
            }
        }
    }
}

#[derive(Clone)]
pub(super) struct ActiveSession {
    pub(super) handle: Handle,
    pub(super) translator: Arc<Mutex<EventTranslator>>,
    pub(super) packet_tap: Arc<SessionPacketTap>,
}

pub(super) struct ClientInner {
    pub(super) generation_id: u64,
    pub(super) state: MumbleClientState,
    pub(super) pending_request: Option<MumbleConnectRequest>,
    pub(super) active_session: Option<ActiveSession>,
    pub(super) session_task: Option<JoinHandle<()>>,
    pub(super) cancel: Arc<CancelSignal>,
}

impl Default for ClientInner {
    fn default() -> Self {
        Self {
            generation_id: 0,
            state: MumbleClientState::default(),
            pending_request: None,
            active_session: None,
            session_task: None,
            cancel: Arc::new(CancelSignal::new()),
        }
    }
}

pub(super) struct ResetOutcome {
    pub(super) gen_id: u64,
    pub(super) old_session: Option<ActiveSession>,
    pub(super) old_task: Option<JoinHandle<()>>,
    pub(super) was_active: bool,
}

pub(super) struct LiveClientCore {
    pub(super) inner: Mutex<ClientInner>,
    pub(super) config: Mutex<LiveMumbleConfig>,
    pub(super) tofu_store: Arc<dyn TofuTrustStore>,
    pub(super) session_pins: SessionPinSet,
    pub(super) identity_provider: Arc<dyn ClientIdentityProvider>,
    pub(super) voice_pipeline: Arc<LiveVoicePipeline>,
    pub(super) event_tx: mpsc::UnboundedSender<AppEvent>,
    pub(super) waker: Arc<dyn UiWaker>,
}

impl LiveClientCore {
    pub(super) fn lock_inner(&self) -> MutexGuard<'_, ClientInner> {
        lock_unpoisoned(&self.inner)
    }

    pub(super) fn config_snapshot(&self) -> LiveMumbleConfig {
        lock_unpoisoned(&self.config).clone()
    }

    pub(super) fn current_generation(&self) -> u64 {
        self.lock_inner().generation_id
    }

    pub(super) fn emit(&self, event: AppEvent) {
        if self.event_tx.send(event).is_ok() {
            self.waker.wake();
        }
    }

    pub(super) fn emit_for_gen(&self, gen_id: u64, event: AppEvent) -> bool {
        if self.current_generation() != gen_id {
            return false;
        }
        self.emit(event);
        true
    }

    pub(super) fn emit_notice(&self, level: NoticeLevel, message: impl Into<String>) {
        self.emit(AppEvent::Notification {
            level,
            message: message.into(),
        });
    }

    /// Bumps generation, swaps cancel token, aborts any background reconnect task,
    /// clears pending/TOFU state, detaches voice transport, and optionally clears session pins.
    pub(super) fn begin_reset(
        &self,
        new_cancel: Arc<CancelSignal>,
        clear_pins: bool,
        disconnect_immediately: bool,
        configure: impl FnOnce(&mut ClientInner, bool),
    ) -> ResetOutcome {
        let (gen_id, old_cancel, old_session, old_task, was_active) = {
            let mut guard = self.lock_inner();
            guard.generation_id = guard.generation_id.wrapping_add(1);
            let gen_id = guard.generation_id;
            let old_cancel = std::mem::replace(&mut guard.cancel, new_cancel);
            let old_session = guard.active_session.take();
            let old_task = guard.session_task.take();
            let was_active = guard.state.phase != ConnectionPhase::Disconnected
                || guard.state.pending_tofu.is_some();
            guard.pending_request = None;
            guard.state.pending_tofu = None;
            configure(&mut guard, was_active);
            (gen_id, old_cancel, old_session, old_task, was_active)
        };

        old_cancel.cancel();
        if let Some(ref task) = old_task {
            task.abort();
        }
        if disconnect_immediately && let Some(ref session) = old_session {
            session.handle.disconnect();
        }
        self.voice_pipeline.detach_transport();
        if clear_pins {
            self.session_pins.clear();
        }

        ResetOutcome {
            gen_id,
            old_session,
            old_task,
            was_active,
        }
    }

    /// Cancels any active session or reconnect loop synchronously without awaiting drain.
    pub(super) fn cancel_all_sync(&self) {
        let _ = self.begin_reset(Arc::new(CancelSignal::new()), true, true, |guard, _| {
            guard.state.active_endpoint = None;
            guard.state.username = None;
            guard.state.phase = ConnectionPhase::Disconnected;
        });
    }
}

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
                session_pins: SessionPinSet::new(),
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
