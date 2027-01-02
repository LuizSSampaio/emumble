//! Non-blocking placeholder Mumble client implementation.

use std::fmt;
use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;
use emumble_core::events::{
    AppEvent, ConnectionPhase, NoopUiWaker, NoticeLevel, TrustedServerCertSummary, UiWaker,
};
use emumble_core::ids::ServerEndpointKey;
use emumble_core::lock_unpoisoned;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::{
    BoxFuture, MumbleClient, MumbleClientState, MumbleConnectRequest, MumbleError,
    PendingTofuChallenge, ServerPingInfo, TofuResolution,
};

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
        let state = lock_unpoisoned(&self.state).clone();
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
            let mut state = lock_unpoisoned(&self.state);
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

impl MumbleClient for StubMumbleClient {
    fn state(&self) -> MumbleClientState {
        lock_unpoisoned(&self.state).clone()
    }

    fn phase(&self) -> ConnectionPhase {
        lock_unpoisoned(&self.state).phase
    }

    fn connect(&self, request: MumbleConnectRequest) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            if let Err(err) = request.validate() {
                let msg = err.to_string();
                {
                    let mut state = lock_unpoisoned(&self.state);
                    state.last_error = Some(msg.clone());
                }
                self.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: msg,
                });
                return Err(err.into());
            }

            {
                let mut state = lock_unpoisoned(&self.state);
                state.phase = ConnectionPhase::Connecting;
                state.active_endpoint = Some(request.endpoint.clone());
                state.username = Some(request.username.clone());
                state.pending_tofu = None;
                state.last_error = None;
            }
            self.emit(AppEvent::ConnectionStateChanged(
                ConnectionPhase::Connecting,
            ));

            debug!(
                endpoint = ?request.endpoint,
                username = %request.username,
                access_token_count = request.access_tokens.len(),
                identity_id = ?request.identity_id,
                "stub mumble connect invoked"
            );

            let err = MumbleError::Unimplemented("connect");
            let msg = err.to_string();
            {
                let mut state = lock_unpoisoned(&self.state);
                state.phase = ConnectionPhase::Disconnected;
                state.last_error = Some(msg.clone());
            }
            self.emit(AppEvent::Notification {
                level: NoticeLevel::Warning,
                message: msg,
            });
            self.emit(AppEvent::ConnectionStateChanged(
                ConnectionPhase::Disconnected,
            ));
            Err(err.into())
        })
    }

    fn disconnect(&self) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async {
            let was_active = {
                let mut state = lock_unpoisoned(&self.state);
                let active =
                    state.phase != ConnectionPhase::Disconnected || state.pending_tofu.is_some();
                state.phase = ConnectionPhase::Disconnected;
                state.active_endpoint = None;
                state.username = None;
                state.pending_tofu = None;
                active
            };
            debug!("stub mumble disconnect invoked");
            if was_active {
                self.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Disconnected,
                ));
            } else {
                self.emit(AppEvent::Notification {
                    level: NoticeLevel::Info,
                    message: "stub mumble disconnect invoked while disconnected".to_owned(),
                });
            }
            Err(MumbleError::Unimplemented("disconnect").into())
        })
    }

    fn resolve_tofu(&self, decision: TofuResolution) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            let (notification, err) = {
                let mut state = lock_unpoisoned(&self.state);
                let Some(pending) = state.pending_tofu.as_ref() else {
                    return Err(MumbleError::NoPendingTofu(decision.endpoint).into());
                };
                let _actual_sha256 = pending.verify_resolution(&decision)?;

                state.pending_tofu = None;
                if !decision.accept {
                    let err = MumbleError::TofuRejected(decision.endpoint);
                    let msg = err.to_string();
                    state.phase = ConnectionPhase::Disconnected;
                    state.active_endpoint = None;
                    state.username = None;
                    state.last_error = Some(msg.clone());
                    (
                        AppEvent::Notification {
                            level: NoticeLevel::Info,
                            message: msg,
                        },
                        err,
                    )
                } else {
                    let err = MumbleError::Unimplemented("connect");
                    let msg = format!(
                        "TOFU certificate accepted (remember={}), but {err}",
                        decision.remember
                    );
                    state.phase = ConnectionPhase::Disconnected;
                    state.last_error = Some(msg.clone());
                    (
                        AppEvent::Notification {
                            level: NoticeLevel::Warning,
                            message: msg,
                        },
                        err,
                    )
                }
            };

            self.emit(notification);
            self.emit(AppEvent::ConnectionStateChanged(
                ConnectionPhase::Disconnected,
            ));
            Err(err.into())
        })
    }

    fn ping_server(
        &self,
        endpoint: ServerEndpointKey,
    ) -> BoxFuture<'_, Result<ServerPingInfo, EmumbleError>> {
        Box::pin(async move {
            debug!(?endpoint, "stub mumble ping_server invoked");
            Err(MumbleError::Unimplemented("ping_server").into())
        })
    }
}
