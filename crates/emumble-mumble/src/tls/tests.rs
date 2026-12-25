//! Test doubles and crypto provider unit tests for `emumble-mumble::tls`.

mod client_config;
mod tofu;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use rustls::ProtocolVersion;
use rustls::client::ResolvesClientCert;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::sign::CertifiedKey;
use rustls::{DigitallySignedStruct, SignatureScheme};

use super::{TlsConfigError, default_crypto_provider, install_crypto_provider, validate_provider};

#[derive(Debug, Default)]
struct RecordingVerifier {
    supported_schemes_calls: AtomicUsize,
    root_hint_calls: AtomicUsize,
    raw_pk_calls: AtomicUsize,
}

impl ServerCertVerifier for RecordingVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Err(rustls::Error::General(
            "recording verifier does not accept certificates".to_owned(),
        ))
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General(
            "recording verifier does not verify signatures".to_owned(),
        ))
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General(
            "recording verifier does not verify signatures".to_owned(),
        ))
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.supported_schemes_calls.fetch_add(1, Ordering::SeqCst);
        vec![
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ED25519,
            SignatureScheme::RSA_PSS_SHA256,
        ]
    }

    fn requires_raw_public_keys(&self) -> bool {
        self.raw_pk_calls.fetch_add(1, Ordering::SeqCst);
        false
    }

    fn root_hint_subjects(&self) -> Option<&[rustls::DistinguishedName]> {
        self.root_hint_calls.fetch_add(1, Ordering::SeqCst);
        None
    }
}

#[derive(Debug, Default)]
struct RecordingClientCertResolver {
    has_certs_calls: AtomicUsize,
    only_raw_pk_calls: AtomicUsize,
}

impl ResolvesClientCert for RecordingClientCertResolver {
    fn resolve(
        &self,
        _root_hint_subjects: &[&[u8]],
        _sigschemes: &[SignatureScheme],
    ) -> Option<Arc<CertifiedKey>> {
        None
    }

    fn only_raw_public_keys(&self) -> bool {
        self.only_raw_pk_calls.fetch_add(1, Ordering::SeqCst);
        false
    }

    fn has_certs(&self) -> bool {
        self.has_certs_calls.fetch_add(1, Ordering::SeqCst);
        true
    }
}

#[test]
fn aws_lc_rs_provider_has_tls12_tls13_kx_and_csprng() {
    let provider = default_crypto_provider();
    validate_provider(&provider).expect("aws-lc-rs provider must be valid");
    assert!(
        provider
            .cipher_suites
            .iter()
            .any(|cs| cs.version().version == ProtocolVersion::TLSv1_3)
    );
    assert!(
        provider
            .cipher_suites
            .iter()
            .any(|cs| cs.version().version == ProtocolVersion::TLSv1_2)
    );
    assert!(!provider.kx_groups.is_empty());

    let mut buf = [0u8; 32];
    provider
        .secure_random
        .fill(&mut buf)
        .expect("CSPRNG fill succeeds");
    assert!(buf.iter().any(|&b| b != 0));
}

#[test]
fn install_crypto_provider_is_idempotent_and_thread_safe() {
    install_crypto_provider().expect("first install succeeds");
    install_crypto_provider().expect("second install succeeds");
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                install_crypto_provider().expect("concurrent install succeeds");
            });
        }
    });
    assert!(CryptoProvider::get_default().is_some());
}

#[test]
fn validate_provider_rejects_empty_suites_empty_kx_and_missing_tls12() {
    let mut no_suites = default_crypto_provider();
    no_suites.cipher_suites.clear();
    assert!(matches!(
        validate_provider(&no_suites),
        Err(TlsConfigError::EmptyCipherSuites)
    ));

    let mut no_kx = default_crypto_provider();
    no_kx.kx_groups.clear();
    assert!(matches!(
        validate_provider(&no_kx),
        Err(TlsConfigError::EmptyKxGroups)
    ));

    let mut no_tls12 = default_crypto_provider();
    no_tls12
        .cipher_suites
        .retain(|suite| suite.version().version != ProtocolVersion::TLSv1_2);
    assert!(matches!(
        validate_provider(&no_tls12),
        Err(TlsConfigError::MissingProtocolVersion { version: "TLSv1.2" })
    ));

    let mut no_tls13 = default_crypto_provider();
    no_tls13
        .cipher_suites
        .retain(|suite| suite.version().version != ProtocolVersion::TLSv1_3);
    assert!(matches!(
        validate_provider(&no_tls13),
        Err(TlsConfigError::MissingProtocolVersion { version: "TLSv1.3" })
    ));
}
