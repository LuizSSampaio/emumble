//! TOFU trust store trait and thread-safe in-memory implementation.

use std::collections::HashMap;
use std::sync::Mutex;

use emumble_core::config::tofu::normalize_sha256_hex;
use emumble_core::error::EmumbleError;
use emumble_core::events::TrustedServerCertSummary;
use emumble_core::ids::ServerEndpointKey;

/// Result of checking a presented server certificate fingerprint against a [`TofuTrustStore`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TofuLookup {
    Matched,
    Unknown,
    Mismatch { expected_sha256: String },
}

/// Persistent or in-memory TOFU trust store keyed by normalized [`ServerEndpointKey`].
pub trait TofuTrustStore: Send + Sync {
    fn lookup(
        &self,
        endpoint: &ServerEndpointKey,
        sha256_hex: &str,
    ) -> Result<TofuLookup, EmumbleError>;

    fn trust_or_replace(
        &self,
        endpoint: &ServerEndpointKey,
        cert: &TrustedServerCertSummary,
    ) -> Result<(), EmumbleError>;
}

/// Thread-safe in-memory [`TofuTrustStore`] suitable for tests and ephemeral sessions.
#[derive(Debug, Default)]
pub struct InMemoryTofuStore {
    entries: Mutex<HashMap<ServerEndpointKey, TrustedServerCertSummary>>,
}

impl InMemoryTofuStore {
    /// Creates an empty in-memory TOFU trust store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the stored certificate summary for `endpoint`, if any.
    pub fn get(&self, endpoint: &ServerEndpointKey) -> Option<TrustedServerCertSummary> {
        let key = canonical_endpoint(endpoint).ok()?;
        let guard = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        guard.get(&key).cloned()
    }

    /// Returns the number of pinned endpoints.
    pub fn len(&self) -> usize {
        let guard = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        guard.len()
    }

    /// Returns `true` when no endpoints are pinned.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl TofuTrustStore for InMemoryTofuStore {
    fn lookup(
        &self,
        endpoint: &ServerEndpointKey,
        sha256_hex: &str,
    ) -> Result<TofuLookup, EmumbleError> {
        let key = canonical_endpoint(endpoint)?;
        let actual = normalize_sha256_hex(sha256_hex)?;
        let guard = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        Ok(match guard.get(&key) {
            None => TofuLookup::Unknown,
            Some(stored) if stored.sha256_hex == actual => TofuLookup::Matched,
            Some(stored) => TofuLookup::Mismatch {
                expected_sha256: stored.sha256_hex.clone(),
            },
        })
    }

    fn trust_or_replace(
        &self,
        endpoint: &ServerEndpointKey,
        cert: &TrustedServerCertSummary,
    ) -> Result<(), EmumbleError> {
        let key = canonical_endpoint(endpoint)?;
        let mut normalized = cert.clone();
        normalized.sha256_hex = normalize_sha256_hex(&cert.sha256_hex)?;
        let mut guard = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        guard.insert(key, normalized);
        Ok(())
    }
}

pub(super) fn canonical_endpoint(
    endpoint: &ServerEndpointKey,
) -> Result<ServerEndpointKey, EmumbleError> {
    ServerEndpointKey::new(endpoint.host(), endpoint.port())
}
