//! Mumble protocol service boundary, DTOs, errors, and non-blocking stub client.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};

use emumble_core::error::EmumbleError;
use emumble_core::events::{
    AppEvent, ConnectionPhase, NoopUiWaker, NoticeLevel, TrustedServerCertSummary, UiWaker,
};
use emumble_core::ids::{IdentityId, ServerEndpointKey};
use thiserror::Error;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::tls::TlsConfigError;

/// Dyn-compatible pinned future alias for asynchronous Mumble client operations.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Summary returned by a Mumble UDP server ping query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerPingInfo {
    pub version: String,
    pub users: u32,
    pub max_users: u32,
    pub allowed_bandwidth: u32,
    pub rtt_ms: u32,
}

/// Parameters required to establish a Mumble control connection.
#[derive(Clone, PartialEq, Eq)]
pub struct MumbleConnectRequest {
    pub endpoint: ServerEndpointKey,
    pub username: String,
    pub password: Option<String>,
    pub access_tokens: Vec<String>,
    pub identity_id: Option<IdentityId>,
}

impl MumbleConnectRequest {
    /// Creates a minimal connection request with no password, tokens, or client identity.
    pub fn new(endpoint: ServerEndpointKey, username: impl Into<String>) -> Self {
        Self {
            endpoint,
            username: username.into(),
            password: None,
            access_tokens: Vec::new(),
            identity_id: None,
        }
    }

    /// Sets the optional server password without trimming or altering it.
    pub fn with_password(mut self, password: impl Into<String>) -> Self {
        self.password = Some(password.into());
        self
    }

    /// Sets the ACL access token list.
    pub fn with_access_tokens(mut self, access_tokens: Vec<String>) -> Self {
        self.access_tokens = access_tokens;
        self
    }

    /// Selects a managed client certificate identity for mutual TLS authentication.
    pub fn with_identity(mut self, identity_id: IdentityId) -> Self {
        self.identity_id = Some(identity_id);
        self
    }

    /// Validates the connection request without altering or logging secrets.
    pub fn validate(&self) -> Result<(), MumbleError> {
        if self.username.trim().is_empty() || self.username.chars().any(char::is_control) {
            return Err(MumbleError::InvalidRequest(
                "username must be non-empty and free of control characters".to_owned(),
            ));
        }
        Ok(())
    }
}

impl fmt::Debug for MumbleConnectRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MumbleConnectRequest")
            .field("endpoint", &self.endpoint)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .field("access_token_count", &self.access_tokens.len())
            .field("identity_id", &self.identity_id)
            .finish()
    }
}

/// Active TOFU server certificate verification challenge awaiting user decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTofuChallenge {
    pub endpoint: ServerEndpointKey,
    pub cert: TrustedServerCertSummary,
    pub previous_sha256: Option<String>,
}

/// User decision resolving a pending TOFU server certificate challenge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TofuResolution {
    pub endpoint: ServerEndpointKey,
    pub sha256_hex: String,
    pub remember: bool,
    pub accept: bool,
}

impl TofuResolution {
    /// Accepts the challenged certificate for this session only.
    pub fn accept_once(endpoint: ServerEndpointKey, sha256_hex: impl Into<String>) -> Self {
        Self {
            endpoint,
            sha256_hex: sha256_hex.into(),
            remember: false,
            accept: true,
        }
    }

    /// Accepts and remembers the challenged certificate for future connections.
    pub fn accept_and_remember(endpoint: ServerEndpointKey, sha256_hex: impl Into<String>) -> Self {
        Self {
            endpoint,
            sha256_hex: sha256_hex.into(),
            remember: true,
            accept: true,
        }
    }

    /// Rejects the challenged certificate and aborts connection.
    pub fn reject(endpoint: ServerEndpointKey, sha256_hex: impl Into<String>) -> Self {
        Self {
            endpoint,
            sha256_hex: sha256_hex.into(),
            remember: false,
            accept: false,
        }
    }
}

/// Snapshot of observable Mumble client session state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MumbleClientState {
    pub phase: ConnectionPhase,
    pub active_endpoint: Option<ServerEndpointKey>,
    pub username: Option<String>,
    pub pending_tofu: Option<PendingTofuChallenge>,
    pub last_error: Option<String>,
}

/// Errors produced by the Mumble protocol domain crate.
#[derive(Debug, Error)]
pub enum MumbleError {
    #[error("mumble client operation is not yet implemented: {0}")]
    Unimplemented(&'static str),

    #[error("invalid mumble request: {0}")]
    InvalidRequest(String),

    #[error("tls configuration error: {0}")]
    Tls(#[from] TlsConfigError),

    #[error("mumble operation '{operation}' is invalid in phase {phase:?}")]
    InvalidState {
        operation: &'static str,
        phase: ConnectionPhase,
    },

    #[error("no pending TOFU challenge matches endpoint {0}")]
    NoPendingTofu(ServerEndpointKey),

    #[error(
        "TOFU fingerprint mismatch for {endpoint}: expected {expected_sha256}, got {actual_sha256}"
    )]
    TofuFingerprintMismatch {
        endpoint: ServerEndpointKey,
        expected_sha256: String,
        actual_sha256: String,
    },

    #[error("TOFU certificate rejected by user for {0}")]
    TofuRejected(ServerEndpointKey),
}

impl From<MumbleError> for EmumbleError {
    fn from(err: MumbleError) -> Self {
        Self::Protocol(err.to_string())
    }
}

/// Dyn-compatible asynchronous boundary for Mumble TLS control and UDP ping operations.
pub trait MumbleClient: Send + Sync {
    /// Returns a snapshot of the current client state.
    fn state(&self) -> MumbleClientState;

    /// Returns the current connection phase.
    fn phase(&self) -> ConnectionPhase {
        self.state().phase
    }

    /// Initiates a Mumble connection using the supplied request parameters.
    fn connect(&self, request: MumbleConnectRequest) -> BoxFuture<'_, Result<(), EmumbleError>>;

    /// Disconnects any active Mumble session.
    fn disconnect(&self) -> BoxFuture<'_, Result<(), EmumbleError>>;

    /// Resolves a pending TOFU server certificate prompt.
    fn resolve_tofu(&self, decision: TofuResolution) -> BoxFuture<'_, Result<(), EmumbleError>>;

    /// Sends a lightweight UDP ping query to probe server occupancy and RTT.
    fn ping_server(
        &self,
        endpoint: ServerEndpointKey,
    ) -> BoxFuture<'_, Result<ServerPingInfo, EmumbleError>>;
}

fn normalize_fingerprint_hex(raw: &str) -> Result<String, MumbleError> {
    let cleaned: String = raw.trim().chars().filter(|&c| c != ':').collect();
    if cleaned.is_empty()
        || !cleaned.len().is_multiple_of(2)
        || !cleaned.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(MumbleError::InvalidRequest(
            "SHA-256 fingerprint must be non-empty even-length hexadecimal".to_owned(),
        ));
    }
    Ok(cleaned.to_ascii_lowercase())
}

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

impl MumbleClient for StubMumbleClient {
    fn state(&self) -> MumbleClientState {
        self.lock_state().clone()
    }

    fn phase(&self) -> ConnectionPhase {
        self.lock_state().phase
    }

    fn connect(&self, request: MumbleConnectRequest) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            if let Err(err) = request.validate() {
                let msg = err.to_string();
                {
                    let mut state = self.lock_state();
                    state.last_error = Some(msg.clone());
                }
                self.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: msg,
                });
                return Err(err.into());
            }

            {
                let mut state = self.lock_state();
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
                let mut state = self.lock_state();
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
                let mut state = self.lock_state();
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
                let mut state = self.lock_state();
                let Some(pending) = state.pending_tofu.as_ref() else {
                    return Err(MumbleError::NoPendingTofu(decision.endpoint).into());
                };
                if pending.endpoint != decision.endpoint {
                    return Err(MumbleError::NoPendingTofu(decision.endpoint).into());
                }

                let expected_sha256 = normalize_fingerprint_hex(&pending.cert.sha256_hex)?;
                let actual_sha256 = normalize_fingerprint_hex(&decision.sha256_hex)?;
                if actual_sha256 != expected_sha256 {
                    return Err(MumbleError::TofuFingerprintMismatch {
                        endpoint: decision.endpoint,
                        expected_sha256,
                        actual_sha256,
                    }
                    .into());
                }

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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    struct CountingWaker(AtomicUsize);

    impl UiWaker for CountingWaker {
        fn wake(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct ReentrantStateWaker {
        client: std::sync::OnceLock<Arc<StubMumbleClient>>,
        reads: AtomicUsize,
    }

    impl UiWaker for ReentrantStateWaker {
        fn wake(&self) {
            if let Some(client) = self.client.get() {
                let _ = client.state();
                self.reads.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    fn sample_endpoint() -> ServerEndpointKey {
        ServerEndpointKey::new("mumble.example.com", 64738).expect("valid endpoint")
    }

    fn sample_cert(sha256_hex: &str) -> TrustedServerCertSummary {
        TrustedServerCertSummary {
            sha256_hex: sha256_hex.to_owned(),
            sha1_hex: None,
            subject: Some("CN=mumble.example.com".to_owned()),
            issuer: Some("CN=mumble.example.com".to_owned()),
            valid_from: None,
            valid_until: None,
        }
    }

    fn assert_send_sync<T: Send + Sync + ?Sized>() {}

    #[test]
    fn stub_starts_disconnected() {
        let client = StubMumbleClient::new();
        assert_eq!(client.phase(), ConnectionPhase::Disconnected);
        assert_eq!(StubMumbleClient::default().state(), client.state());
        assert_send_sync::<StubMumbleClient>();
        assert_send_sync::<dyn MumbleClient>();
    }

    #[tokio::test]
    async fn stub_disconnect_returns_protocol_error() {
        let client = StubMumbleClient::new();
        let err = client
            .disconnect()
            .await
            .expect_err("stub disconnect must return Err");
        assert!(matches!(err, EmumbleError::Protocol(_)));
    }

    #[test]
    fn connect_request_debug_redacts_password_and_tokens() {
        let req = MumbleConnectRequest {
            endpoint: sample_endpoint(),
            username: "alice".to_owned(),
            password: Some("super-secret-password".to_owned()),
            access_tokens: vec!["secret-acl-token".to_owned()],
            identity_id: Some(IdentityId::parse("id-1").expect("valid identity id")),
        };

        let dbg = format!("{req:?}");
        assert!(!dbg.contains("super-secret-password"), "dbg={dbg}");
        assert!(!dbg.contains("secret-acl-token"), "dbg={dbg}");
        assert!(dbg.contains("[REDACTED]"), "dbg={dbg}");
        assert!(dbg.contains("access_token_count: 1"), "dbg={dbg}");

        let no_pw = MumbleConnectRequest::new(sample_endpoint(), "bob");
        let dbg_none = format!("{no_pw:?}");
        assert!(!dbg_none.contains("[REDACTED]"), "dbg={dbg_none}");
        assert!(dbg_none.contains("access_token_count: 0"), "dbg={dbg_none}");
    }

    #[test]
    fn connect_request_validation_rejects_empty_and_control_username() {
        for bad_name in ["", "   ", "alice\n", "a\0b"] {
            let req = MumbleConnectRequest::new(sample_endpoint(), bad_name);
            assert!(
                matches!(req.validate(), Err(MumbleError::InvalidRequest(_))),
                "bad_name={bad_name:?}"
            );
        }

        let valid = MumbleConnectRequest::new(sample_endpoint(), "alice")
            .with_password("  spaced secret  ")
            .with_access_tokens(vec!["t1".to_owned()])
            .with_identity(IdentityId::parse("id-2").unwrap());
        valid.validate().expect("valid request");
    }

    #[tokio::test]
    async fn stub_connect_emits_honest_events_and_wakes_ui() {
        let waker = Arc::new(CountingWaker(AtomicUsize::new(0)));
        let (tx, mut rx) = mpsc::channel(8);
        let client = StubMumbleClient::with_events(waker.clone(), tx);

        let err = client
            .connect(MumbleConnectRequest::new(sample_endpoint(), "alice"))
            .await
            .expect_err("stub connect must return Err");
        assert!(matches!(err, EmumbleError::Protocol(_)));
        assert_eq!(client.phase(), ConnectionPhase::Disconnected);
        assert!(client.state().last_error.is_some());
        assert!(waker.0.load(Ordering::SeqCst) >= 3);

        let ev1 = rx.try_recv().expect("connecting event");
        let ev2 = rx.try_recv().expect("warning event");
        let ev3 = rx.try_recv().expect("disconnected event");
        assert_eq!(
            ev1,
            AppEvent::ConnectionStateChanged(ConnectionPhase::Connecting)
        );
        assert!(matches!(
            ev2,
            AppEvent::Notification {
                level: NoticeLevel::Warning,
                ..
            }
        ));
        assert_eq!(
            ev3,
            AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnected)
        );
    }

    #[tokio::test]
    async fn stub_connect_invalid_username_returns_error_without_connecting() {
        let (tx, mut rx) = mpsc::channel(4);
        let client = StubMumbleClient::with_events(Arc::new(NoopUiWaker), tx);

        let err = client
            .connect(MumbleConnectRequest::new(sample_endpoint(), "   "))
            .await
            .expect_err("invalid username must fail");
        assert!(matches!(err, EmumbleError::Protocol(_)));
        assert_eq!(client.phase(), ConnectionPhase::Disconnected);
        assert!(matches!(
            rx.try_recv().unwrap(),
            AppEvent::Notification {
                level: NoticeLevel::Error,
                ..
            }
        ));
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn stub_event_sink_full_and_closed_do_not_panic_or_block() {
        let waker = Arc::new(CountingWaker(AtomicUsize::new(0)));
        let (tx, rx) = mpsc::channel(1);
        tx.try_send(AppEvent::BackendReady).unwrap();
        let client = StubMumbleClient::with_events(waker.clone(), tx);

        let err = client
            .connect(MumbleConnectRequest::new(sample_endpoint(), "alice"))
            .await
            .expect_err("stub connect returns Err");
        assert!(matches!(err, EmumbleError::Protocol(_)));
        assert!(waker.0.load(Ordering::SeqCst) >= 3);
        drop(rx);

        let err = client
            .connect(MumbleConnectRequest::new(sample_endpoint(), "alice"))
            .await
            .expect_err("closed sink still returns Err");
        assert!(matches!(err, EmumbleError::Protocol(_)));
    }

    #[tokio::test]
    async fn stub_tofu_challenge_accept_reject_mismatch_and_missing() {
        let endpoint = sample_endpoint();
        let other = ServerEndpointKey::new("other.example.com", 64738).unwrap();
        let (tx, mut rx) = mpsc::channel(16);
        let client = StubMumbleClient::with_events(Arc::new(NoopUiWaker), tx);

        // No pending challenge.
        let err = client
            .resolve_tofu(TofuResolution::accept_once(endpoint.clone(), "aa:bb"))
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("no pending TOFU")));

        client.queue_stub_tofu_challenge(endpoint.clone(), sample_cert("aa:bb:cc:dd"), None);
        assert_eq!(client.phase(), ConnectionPhase::TofuPromptRequired);

        // Wrong endpoint keeps challenge pending.
        let err = client
            .resolve_tofu(TofuResolution::accept_once(other, "aabbccdd"))
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("no pending TOFU")));
        assert!(client.state().pending_tofu.is_some());

        // Invalid hex keeps challenge pending.
        let err = client
            .resolve_tofu(TofuResolution::accept_once(endpoint.clone(), "zz"))
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("hexadecimal")));
        assert!(client.state().pending_tofu.is_some());

        // Mismatch keeps challenge pending.
        let err = client
            .resolve_tofu(TofuResolution::accept_once(endpoint.clone(), "00112233"))
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("mismatch")));
        assert!(client.state().pending_tofu.is_some());

        // Reject clears challenge and disconnects.
        let err = client
            .resolve_tofu(TofuResolution::reject(endpoint.clone(), "AA:BB:CC:DD"))
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("rejected")));
        assert_eq!(client.phase(), ConnectionPhase::Disconnected);
        assert!(client.state().pending_tofu.is_none());

        // Accept normalizes colon/uppercase, clears challenge, and honestly stays Disconnected.
        client.queue_stub_tofu_challenge(
            endpoint.clone(),
            sample_cert("aa:bb:cc:dd"),
            Some("11223344".to_owned()),
        );
        let err = client
            .resolve_tofu(TofuResolution::accept_and_remember(endpoint, "AA:BB:CC:DD"))
            .await
            .unwrap_err();
        assert!(matches!(err, EmumbleError::Protocol(ref m) if m.contains("not yet implemented")));
        assert_eq!(client.phase(), ConnectionPhase::Disconnected);
        assert!(client.state().pending_tofu.is_none());

        let mut saw_tofu_challenge = false;
        while let Ok(ev) = rx.try_recv() {
            if matches!(ev, AppEvent::TofuChallenge { .. }) {
                saw_tofu_challenge = true;
            }
        }
        assert!(saw_tofu_challenge);
    }

    #[tokio::test]
    async fn stub_waker_may_reentrantly_read_state_without_deadlock() {
        let waker = Arc::new(ReentrantStateWaker {
            client: std::sync::OnceLock::new(),
            reads: AtomicUsize::new(0),
        });
        let client = Arc::new(StubMumbleClient::with_waker(waker.clone()));
        let _ = waker.client.set(client.clone());

        let _ = client
            .connect(MumbleConnectRequest::new(sample_endpoint(), "alice"))
            .await;
        assert!(waker.reads.load(Ordering::SeqCst) >= 3);
    }

    #[tokio::test]
    async fn stub_ping_server_returns_protocol_error() {
        let client = StubMumbleClient::new();
        let err = client
            .ping_server(sample_endpoint())
            .await
            .expect_err("stub ping_server must return Err");
        assert!(matches!(err, EmumbleError::Protocol(_)));
    }
}
