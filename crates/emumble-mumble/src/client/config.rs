//! Configuration, cancellation signal, and shared core state for [`super::LiveMumbleClient`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use emumble_core::config::audio::AudioSettings;
use emumble_core::events::{AppEvent, ConnectionPhase, NoticeLevel, UiWaker};
use mumble_client_protocol::Handle;
use tokio::sync::{Notify, mpsc};

use crate::session::{EventTranslator, SessionPacketTap};
use crate::tls::tofu::{SessionPinSet, TofuTrustStore};
use crate::traits::{ClientIdentityProvider, MumbleClientState, MumbleConnectRequest};
use crate::voice::{DEFAULT_JITTER_LATENCY_MS, LiveVoicePipeline};

/// Configuration for [`super::LiveMumbleClient`] timeouts, reconnect backoff, and voice pipeline.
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
    pub(super) cancel: Arc<CancelSignal>,
}

impl Default for ClientInner {
    fn default() -> Self {
        Self {
            generation_id: 0,
            state: MumbleClientState::default(),
            pending_request: None,
            active_session: None,
            cancel: Arc::new(CancelSignal::new()),
        }
    }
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
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(super) fn config_snapshot(&self) -> LiveMumbleConfig {
        self.config
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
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

    pub(super) fn clear_session_pins(&self) {
        self.session_pins
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }

    /// Cancels any active session or reconnect loop synchronously without awaiting drain.
    pub(super) fn cancel_all_sync(&self) {
        let (old_cancel, old_session) = {
            let mut guard = self.lock_inner();
            guard.generation_id = guard.generation_id.wrapping_add(1);
            let old_cancel = std::mem::replace(&mut guard.cancel, Arc::new(CancelSignal::new()));
            let old_session = guard.active_session.take();
            guard.pending_request = None;
            guard.state.pending_tofu = None;
            guard.state.active_endpoint = None;
            guard.state.username = None;
            guard.state.phase = ConnectionPhase::Disconnected;
            (old_cancel, old_session)
        };
        old_cancel.cancel();
        if let Some(session) = old_session {
            session.handle.disconnect();
        }
        self.voice_pipeline.detach_transport();
        self.clear_session_pins();
    }
}
