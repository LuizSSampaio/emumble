//! `rustls` and `mumble-client-protocol` TOFU certificate verifiers.

use std::collections::HashSet;
use std::fmt;
use std::sync::{Arc, Mutex};

use emumble_core::ids::ServerEndpointKey;
use mumble_client_protocol::{CertVerifier, ServerCert};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, SignatureScheme};
use tracing::{debug, warn};

use super::store::{TofuLookup, TofuTrustStore, canonical_endpoint};
use crate::tls::cert_parse::{ParsedCertDetails, extract_cert_details};
use crate::tls::provider::default_crypto_provider;
use crate::traits::PendingTofuChallenge;

/// Shared slot capturing the latest rejected TOFU challenge alongside parsed SAN entries.
pub type PendingTofuSlot = Arc<Mutex<Option<(PendingTofuChallenge, Vec<String>)>>>;

/// Shared in-memory set of session-only `(endpoint, sha256_hex)` certificate pins.
pub type SessionPinSet = Arc<Mutex<HashSet<(ServerEndpointKey, String)>>>;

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
        Self::with_pending_slot(endpoint, store, session_pins, Arc::new(Mutex::new(None)))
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
        let mut guard = self
            .pending_challenge
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        guard.take()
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
    let pending: PendingTofuSlot = Arc::new(Mutex::new(None));
    let pending_clone = Arc::clone(&pending);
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
    let Ok(canonical) = canonical_endpoint(endpoint) else {
        return false;
    };
    let is_session_pinned = {
        let pins = session_pins.lock().unwrap_or_else(|p| p.into_inner());
        pins.contains(&(canonical.clone(), details.sha256_hex.clone()))
    };
    if is_session_pinned {
        debug!(%canonical, sha256 = %details.sha256_hex, "accepted server certificate via session pin");
        clear_pending(pending_slot);
        return true;
    }

    match store.lookup(&canonical, &details.sha256_hex) {
        Ok(TofuLookup::Matched) => {
            debug!(%canonical, sha256 = %details.sha256_hex, "accepted server certificate via TOFU store");
            clear_pending(pending_slot);
            true
        }
        Ok(TofuLookup::Unknown) => {
            let challenge = PendingTofuChallenge {
                endpoint: canonical,
                cert: details.to_summary(),
                previous_sha256: None,
            };
            store_pending(pending_slot, challenge, details.san);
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
            store_pending(pending_slot, challenge, details.san);
            false
        }
        Err(err) => {
            warn!(%canonical, error = %err, "TOFU store lookup failed");
            false
        }
    }
}

fn clear_pending(pending_slot: &PendingTofuSlot) {
    let mut guard = pending_slot.lock().unwrap_or_else(|p| p.into_inner());
    *guard = None;
}

fn store_pending(
    pending_slot: &PendingTofuSlot,
    challenge: PendingTofuChallenge,
    san: Vec<String>,
) {
    let mut guard = pending_slot.lock().unwrap_or_else(|p| p.into_inner());
    *guard = Some((challenge, san));
}
