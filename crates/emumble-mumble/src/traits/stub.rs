//! Non-blocking placeholder Mumble client implementation.

mod client;

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

use emumble_core::events::{
    AppEvent, ConnectionPhase, NoopUiWaker, TrustedServerCertSummary, UiWaker,
};
use emumble_core::ids::ServerEndpointKey;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::types::{MumbleClientState, PendingTofuChallenge};

/// Placeholder Mumble client implementation emitting honest non-blocking [`AppEvent`]s.
pub struct StubMumbleClient {
    state: Mutex<MumbleClientState>,
    waker: Arc<dyn UiWaker>,
    event_tx: Option<mpsc::Sender<AppEvent>>,
}

impl Default for StubMumbleClient {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for StubMumbleClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.lock_state().clone();
        f.debug_struct("StubMumbleClient")
            .field("state", &state)
            .field("has_event_sink", &self.event_tx.is_some())
            .finish_non_exhaustive()
    }
}

impl StubMumbleClient {
    /// Creates a disconnected stub Mumble client with a no-op UI waker and no event channel.
    pub fn new() -> Self {
        Self::with_waker(Arc::new(NoopUiWaker))
    }

    /// Creates a stub Mumble client wired to a UI waker.
    pub fn with_waker(waker: Arc<dyn UiWaker>) -> Self {
        Self {
            state: Mutex::new(MumbleClientState::default()),
            waker,
            event_tx: None,
        }
    }

    /// Creates a stub Mumble client wired to both a UI waker and a bounded event sender.
    pub fn with_events(waker: Arc<dyn UiWaker>, event_tx: mpsc::Sender<AppEvent>) -> Self {
        Self {
            state: Mutex::new(MumbleClientState::default()),
            waker,
            event_tx: Some(event_tx),
        }
    }

    /// Queues a synthetic TOFU challenge so UI/bridge tests can exercise `resolve_tofu`.
    pub fn queue_stub_tofu_challenge(
        &self,
        endpoint: ServerEndpointKey,
        cert: TrustedServerCertSummary,
        previous_sha256: Option<String>,
    ) {
        {
            let mut state = self.lock_state();
            state.phase = ConnectionPhase::TofuPromptRequired;
            state.active_endpoint = Some(endpoint.clone());
            state.last_error = None;
            state.pending_tofu = Some(PendingTofuChallenge {
                endpoint: endpoint.clone(),
                cert: cert.clone(),
                previous_sha256: previous_sha256.clone(),
            });
        }
        self.emit(AppEvent::ConnectionStateChanged(
            ConnectionPhase::TofuPromptRequired,
        ));
        self.emit(AppEvent::TofuChallenge {
            endpoint,
            cert,
            previous_sha256,
        });
    }

    fn lock_state(&self) -> MutexGuard<'_, MumbleClientState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn emit(&self, event: AppEvent) {
        if let Some(tx) = &self.event_tx {
            match tx.try_send(event) {
                Ok(()) => self.waker.wake(),
                Err(mpsc::error::TrySendError::Full(_)) => {
                    warn!("stub mumble event channel is full; dropping event");
                    self.waker.wake();
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    debug!("stub mumble event channel is closed; event not delivered");
                }
            }
        } else {
            self.waker.wake();
        }
    }
}
