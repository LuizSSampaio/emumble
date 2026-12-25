//! Mumble protocol DTOs, errors, and dyn-compatible client trait.

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use emumble_core::error::EmumbleError;
use emumble_core::events::{ConnectionPhase, TrustedServerCertSummary};
use emumble_core::ids::{IdentityId, ServerEndpointKey};
use thiserror::Error;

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

    #[error("TOFU verification required for {0}")]
    TofuVerificationRequired(ServerEndpointKey),

    #[error("server rejected login ({reason}): {message}")]
    ServerRejected { reason: String, message: String },

    #[error("mumble connection failed: {0}")]
    ConnectionFailed(String),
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
