//! Trust-On-First-Use (TOFU) trust stores and `rustls` / `mumble-client-protocol` verifiers.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, Mutex};

use emumble_core::config::tofu::normalize_sha256_hex;
use emumble_core::error::EmumbleError;
use emumble_core::events::TrustedServerCertSummary;
use emumble_core::ids::ServerEndpointKey;
use emumble_core::lock_unpoisoned;
use mumble_client_protocol::{CertVerifier, ServerCert};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, SignatureScheme};
use tracing::{debug, warn};

use crate::tls::cert_parse::{ParsedCertDetails, extract_cert_details};
use crate::tls::config::default_crypto_provider;
use crate::traits::PendingTofuChallenge;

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
        let key = endpoint.canonicalized().ok()?;
        lock_unpoisoned(&self.entries).get(&key).cloned()
    }

    /// Returns the number of pinned endpoints.
    pub fn len(&self) -> usize {
        lock_unpoisoned(&self.entries).len()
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
        let key = endpoint.canonicalized()?;
        let actual = normalize_sha256_hex(sha256_hex)?;
        let guard = lock_unpoisoned(&self.entries);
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
        let key = endpoint.canonicalized()?;
        let mut normalized = cert.clone();
        normalized.sha256_hex = normalize_sha256_hex(&cert.sha256_hex)?;
        lock_unpoisoned(&self.entries).insert(key, normalized);
        Ok(())
    }
}

type PendingTofuEntry = (PendingTofuChallenge, Vec<String>);

/// Shared slot capturing the latest rejected TOFU challenge alongside parsed SAN entries.
#[derive(Clone, Default, Debug)]
pub struct PendingTofuSlot(Arc<Mutex<Option<PendingTofuEntry>>>);

impl PendingTofuSlot {
    /// Creates an empty pending challenge slot.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a pending challenge slot seeded with an initial challenge and SAN list.
    pub fn with_initial(challenge: PendingTofuChallenge, san: Vec<String>) -> Self {
        Self(Arc::new(Mutex::new(Some((challenge, san)))))
    }

    /// Stores the latest rejected TOFU challenge and SAN entries.
    pub fn set(&self, challenge: PendingTofuChallenge, san: Vec<String>) {
        *lock_unpoisoned(&self.0) = Some((challenge, san));
    }

    /// Takes and clears the currently stored challenge and SAN entries, if any.
    pub fn take(&self) -> Option<(PendingTofuChallenge, Vec<String>)> {
        lock_unpoisoned(&self.0).take()
    }

    /// Clears any stored pending challenge.
    pub fn clear(&self) {
        *lock_unpoisoned(&self.0) = None;
    }
}

/// Shared in-memory set of session-only `(endpoint, sha256_hex)` certificate pins.
#[derive(Clone, Default, Debug)]
pub struct SessionPinSet(Arc<Mutex<HashSet<(ServerEndpointKey, String)>>>);

impl SessionPinSet {
    /// Creates an empty session pin set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts a canonicalized `(endpoint, sha256_hex)` pin into the session set.
    pub fn insert(
        &self,
        endpoint: &ServerEndpointKey,
        sha256_hex: String,
    ) -> Result<(), EmumbleError> {
        let canonical = endpoint.canonicalized()?;
        lock_unpoisoned(&self.0).insert((canonical, sha256_hex));
        Ok(())
    }

    /// Returns `true` when the canonicalized endpoint + fingerprint pair is pinned for this session.
    pub fn contains(&self, endpoint: &ServerEndpointKey, sha256_hex: &str) -> bool {
        let Ok(canonical) = endpoint.canonicalized() else {
            return false;
        };
        lock_unpoisoned(&self.0).contains(&(canonical, sha256_hex.to_owned()))
    }

    /// Removes all session-only certificate pins.
    pub fn clear(&self) {
        lock_unpoisoned(&self.0).clear();
    }
}

/// `rustls` [`ServerCertVerifier`] enforcing strict `(endpoint, sha256_hex)` TOFU pinning while
/// verifying TLS 1.2/1.3 handshake signatures via `aws-lc-rs`.
///
/// Self-signed, expired, and SAN-mismatched certificates are never rejected by WebPKI checks;
/// handshake signature ownership is always verified, and trust is gated strictly on TOFU pins.
pub struct TofuServerCertVerifier {
    endpoint: ServerEndpointKey,
    store: Arc<dyn TofuTrustStore>,
    session_pins: SessionPinSet,
    provider: Arc<CryptoProvider>,
    pending_challenge: PendingTofuSlot,
}

impl fmt::Debug for TofuServerCertVerifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TofuServerCertVerifier")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

impl TofuServerCertVerifier {
    /// Creates a TOFU verifier backed by `aws-lc-rs` and a fresh pending challenge slot.
    pub fn new(
        endpoint: ServerEndpointKey,
        store: Arc<dyn TofuTrustStore>,
        session_pins: SessionPinSet,
    ) -> Self {
        Self::with_pending_slot(endpoint, store, session_pins, PendingTofuSlot::new())
    }

    /// Creates a TOFU verifier sharing an existing [`PendingTofuSlot`].
    pub fn with_pending_slot(
        endpoint: ServerEndpointKey,
        store: Arc<dyn TofuTrustStore>,
        session_pins: SessionPinSet,
        pending_challenge: PendingTofuSlot,
    ) -> Self {
        Self {
            endpoint,
            store,
            session_pins,
            provider: Arc::new(default_crypto_provider()),
            pending_challenge,
        }
    }

    /// Overrides the `rustls` crypto provider used for handshake signature verification.
    pub fn with_provider(mut self, provider: Arc<CryptoProvider>) -> Self {
        self.provider = provider;
        self
    }

    /// Returns a handle to the shared pending TOFU challenge slot.
    pub fn pending_slot(&self) -> &PendingTofuSlot {
        &self.pending_challenge
    }

    /// Takes the most recently recorded TOFU challenge and its SAN list, if any.
    pub fn take_pending_challenge(&self) -> Option<(PendingTofuChallenge, Vec<String>)> {
        self.pending_challenge.take()
    }

    fn verify_tofu_pin(&self, leaf_der: &[u8]) -> Result<(), rustls::Error> {
        let details = extract_cert_details(leaf_der)
            .map_err(|_| rustls::Error::InvalidCertificate(CertificateError::BadEncoding))?;
        if evaluate_tofu_decision(
            &self.endpoint,
            &*self.store,
            &self.session_pins,
            &self.pending_challenge,
            details,
        ) {
            Ok(())
        } else {
            Err(rustls::Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ))
        }
    }
}

impl ServerCertVerifier for TofuServerCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.verify_tofu_pin(end_entity.as_ref())?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Builds a `mumble_client_protocol::CertVerifier` closure paired with a shared
/// [`PendingTofuSlot`] that records any unknown or mismatched challenge and its SANs.
pub fn build_protocol_cert_verifier(
    endpoint: ServerEndpointKey,
    store: Arc<dyn TofuTrustStore>,
    session_pins: SessionPinSet,
) -> (CertVerifier, PendingTofuSlot) {
    let pending = PendingTofuSlot::new();
    let pending_clone = pending.clone();
    let verifier: CertVerifier = Arc::new(move |server_cert: &ServerCert| {
        let Some(leaf) = server_cert.chain.first() else {
            warn!(%endpoint, "server presented empty TLS certificate chain");
            return false;
        };
        let Ok(details) = extract_cert_details(leaf.as_ref()) else {
            warn!(%endpoint, "failed to parse presented server X.509 certificate");
            return false;
        };
        evaluate_tofu_decision(&endpoint, &*store, &session_pins, &pending_clone, details)
    });
    (verifier, pending)
}

fn evaluate_tofu_decision(
    endpoint: &ServerEndpointKey,
    store: &dyn TofuTrustStore,
    session_pins: &SessionPinSet,
    pending_slot: &PendingTofuSlot,
    details: ParsedCertDetails,
) -> bool {
    let Ok(canonical) = endpoint.canonicalized() else {
        return false;
    };
    if session_pins.contains(&canonical, &details.sha256_hex) {
        debug!(%canonical, sha256 = %details.sha256_hex, "accepted server certificate via session pin");
        pending_slot.clear();
        return true;
    }

    match store.lookup(&canonical, &details.sha256_hex) {
        Ok(TofuLookup::Matched) => {
            debug!(%canonical, sha256 = %details.sha256_hex, "accepted server certificate via TOFU store");
            pending_slot.clear();
            true
        }
        Ok(TofuLookup::Unknown) => {
            let challenge = PendingTofuChallenge {
                endpoint: canonical,
                cert: details.to_summary(),
                previous_sha256: None,
            };
            pending_slot.set(challenge, details.san);
            false
        }
        Ok(TofuLookup::Mismatch { expected_sha256 }) => {
            warn!(
                %canonical,
                expected = %expected_sha256,
                actual = %details.sha256_hex,
                "TOFU server certificate fingerprint mismatch"
            );
            let challenge = PendingTofuChallenge {
                endpoint: canonical,
                cert: details.to_summary(),
                previous_sha256: Some(expected_sha256),
            };
            pending_slot.set(challenge, details.san);
            false
        }
        Err(err) => {
            warn!(%canonical, error = %err, "TOFU store lookup failed");
            false
        }
    }
}
