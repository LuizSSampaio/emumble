//! `rustls` TLS configuration helpers standardized on the `aws-lc-rs` crypto provider.
//!
//! Workspace crates use `aws-lc-rs` rather than `ring` so Linux-to-MinGW Windows
//! cross-compilation (`x86_64-pc-windows-gnu`) builds cleanly with `nasm`.
//! No permissive `AcceptAllVerifier` is exported here; callers must inject a real TOFU
//! [`ServerCertVerifier`] implementation (wired in Phase 2, `#3`).

use std::fmt;
use std::sync::Arc;

use emumble_core::error::EmumbleError;
use emumble_core::ids::ServerEndpointKey;
pub use rustls::client::ResolvesClientCert;
pub use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
pub use rustls::crypto::CryptoProvider;
pub use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
pub use rustls::sign::CertifiedKey;
pub use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme};
use rustls::{ProtocolVersion, crypto::aws_lc_rs};
use thiserror::Error;
use tracing::debug;

/// Errors raised while validating crypto providers or constructing TLS client configs.
#[derive(Debug, Error)]
pub enum TlsConfigError {
    #[error("TLS crypto provider exposes no cipher suites")]
    EmptyCipherSuites,

    #[error("TLS crypto provider exposes no key exchange groups")]
    EmptyKxGroups,

    #[error("TLS crypto provider is missing cipher suites for required version {version}")]
    MissingProtocolVersion { version: &'static str },

    #[error("failed to configure TLS protocol versions: {0}")]
    ProtocolVersions(#[source] rustls::Error),

    #[error("failed to configure TLS client authentication certificate: {0}")]
    ClientAuthCert(#[source] rustls::Error),

    #[error("invalid TLS server name for host '{host}': {reason}")]
    InvalidServerName { host: String, reason: String },
}

impl From<TlsConfigError> for EmumbleError {
    fn from(err: TlsConfigError) -> Self {
        Self::Protocol(err.to_string())
    }
}

/// Returns the workspace-standard `rustls` crypto provider backed by `aws-lc-rs`.
pub fn default_crypto_provider() -> CryptoProvider {
    aws_lc_rs::default_provider()
}

/// Installs the `aws-lc-rs` crypto provider as the process-wide `rustls` default.
///
/// This function is idempotent and thread-safe: repeated or concurrent calls return `Ok(())`
/// once any provider is installed.
pub fn install_crypto_provider() -> Result<(), EmumbleError> {
    if CryptoProvider::get_default().is_some() {
        return Ok(());
    }
    if default_crypto_provider().install_default().is_err() {
        debug!("rustls crypto provider was already installed concurrently");
    }
    Ok(())
}

/// Validates that `provider` supplies key exchange groups and both TLS 1.2 and TLS 1.3 suites.
pub fn validate_provider(provider: &CryptoProvider) -> Result<(), TlsConfigError> {
    if provider.cipher_suites.is_empty() {
        return Err(TlsConfigError::EmptyCipherSuites);
    }
    if provider.kx_groups.is_empty() {
        return Err(TlsConfigError::EmptyKxGroups);
    }
    let has_tls13 = provider
        .cipher_suites
        .iter()
        .any(|suite| suite.version().version == ProtocolVersion::TLSv1_3);
    if !has_tls13 {
        return Err(TlsConfigError::MissingProtocolVersion { version: "TLSv1.3" });
    }
    let has_tls12 = provider
        .cipher_suites
        .iter()
        .any(|suite| suite.version().version == ProtocolVersion::TLSv1_2);
    if !has_tls12 {
        return Err(TlsConfigError::MissingProtocolVersion { version: "TLSv1.2" });
    }
    Ok(())
}

/// Builder for a Mumble `rustls::ClientConfig` supporting custom TOFU server verification
/// and optional client certificate resolution.
pub struct TofuTlsConfig {
    provider: Arc<CryptoProvider>,
    verifier: Arc<dyn ServerCertVerifier>,
    client_cert_resolver: Option<Arc<dyn ResolvesClientCert>>,
    enable_sni: bool,
}

impl fmt::Debug for TofuTlsConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TofuTlsConfig")
            .field("verifier", &self.verifier)
            .field(
                "has_client_cert_resolver",
                &self.client_cert_resolver.is_some(),
            )
            .field("enable_sni", &self.enable_sni)
            .finish_non_exhaustive()
    }
}

impl TofuTlsConfig {
    /// Creates a builder backed by `aws-lc-rs` with SNI enabled and no client certificate.
    pub fn new(verifier: Arc<dyn ServerCertVerifier>) -> Self {
        Self {
            provider: Arc::new(default_crypto_provider()),
            verifier,
            client_cert_resolver: None,
            enable_sni: true,
        }
    }

    /// Overrides the crypto provider used for this client configuration.
    pub fn with_provider(mut self, provider: Arc<CryptoProvider>) -> Self {
        self.provider = provider;
        self
    }

    /// Installs an optional dynamic client certificate resolver for mutual TLS identity auth.
    pub fn with_client_cert_resolver(mut self, resolver: Arc<dyn ResolvesClientCert>) -> Self {
        self.client_cert_resolver = Some(resolver);
        self
    }

    /// Controls whether the TLS `ClientHello` includes the Server Name Indication extension.
    pub fn with_sni(mut self, enable_sni: bool) -> Self {
        self.enable_sni = enable_sni;
        self
    }

    /// Validates the provider and builds the `rustls::ClientConfig`.
    pub fn build(self) -> Result<ClientConfig, TlsConfigError> {
        validate_provider(&self.provider)?;
        let builder = ClientConfig::builder_with_provider(self.provider)
            .with_safe_default_protocol_versions()
            .map_err(TlsConfigError::ProtocolVersions)?
            .dangerous()
            .with_custom_certificate_verifier(self.verifier);

        let mut config = match self.client_cert_resolver {
            Some(resolver) => builder.with_client_cert_resolver(resolver),
            None => builder.with_no_client_auth(),
        };
        config.enable_sni = self.enable_sni;
        Ok(config)
    }
}

/// Builds a `rustls::ClientConfig` wired with `aws-lc-rs`, a custom TOFU verifier, and an
/// optional client certificate resolver.
pub fn build_client_config(
    tofu_verifier: Arc<dyn ServerCertVerifier>,
    client_cert_resolver: Option<Arc<dyn ResolvesClientCert>>,
) -> Result<ClientConfig, TlsConfigError> {
    let mut builder = TofuTlsConfig::new(tofu_verifier);
    if let Some(resolver) = client_cert_resolver {
        builder = builder.with_client_cert_resolver(resolver);
    }
    builder.build()
}

/// Builds a `rustls::ClientConfig` wired with `aws-lc-rs`, a custom TOFU verifier, and a
/// static client certificate chain + private key parsed by `aws-lc-rs`.
pub fn build_client_config_with_client_auth_cert(
    tofu_verifier: Arc<dyn ServerCertVerifier>,
    cert_chain: Vec<CertificateDer<'static>>,
    key_der: PrivateKeyDer<'static>,
) -> Result<ClientConfig, TlsConfigError> {
    let provider = Arc::new(default_crypto_provider());
    validate_provider(&provider)?;
    ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(TlsConfigError::ProtocolVersions)?
        .dangerous()
        .with_custom_certificate_verifier(tofu_verifier)
        .with_client_auth_cert(cert_chain, key_der)
        .map_err(TlsConfigError::ClientAuthCert)
}

/// Converts a normalized [`ServerEndpointKey`] host into a `rustls` [`ServerName`].
pub fn server_name_from_endpoint(
    endpoint: &ServerEndpointKey,
) -> Result<ServerName<'static>, TlsConfigError> {
    ServerName::try_from(endpoint.host().to_owned()).map_err(|err| {
        TlsConfigError::InvalidServerName {
            host: endpoint.host().to_owned(),
            reason: err.to_string(),
        }
    })
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::net::Ipv6Addr;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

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

    #[test]
    fn build_client_config_wires_custom_tofu_verifier_and_no_client_auth() {
        let verifier = Arc::new(RecordingVerifier::default());
        let cfg = build_client_config(verifier.clone(), None).expect("config builds");
        assert!(!cfg.client_auth_cert_resolver.has_certs());
        assert!(cfg.enable_sni);

        let server_name = ServerName::try_from("mumble.example.com".to_owned()).unwrap();
        let mut conn = ClientConnection::new(Arc::new(cfg), server_name)
            .expect("ClientConnection initializes");

        assert!(verifier.supported_schemes_calls.load(Ordering::SeqCst) >= 1);
        assert!(verifier.root_hint_calls.load(Ordering::SeqCst) >= 1);
        assert!(verifier.raw_pk_calls.load(Ordering::SeqCst) >= 1);

        let mut client_hello = Vec::new();
        let written = conn
            .write_tls(&mut client_hello)
            .expect("write ClientHello succeeds");
        assert!(written > 6);
        assert_eq!(client_hello[0], 0x16, "TLS handshake content type");
        assert_eq!(client_hello[5], 0x01, "ClientHello handshake type");
    }

    #[test]
    fn build_client_config_wires_custom_client_cert_resolver() {
        let verifier = Arc::new(RecordingVerifier::default());
        let resolver = Arc::new(RecordingClientCertResolver::default());
        let cfg = build_client_config(verifier, Some(resolver.clone())).expect("config builds");
        assert!(cfg.client_auth_cert_resolver.has_certs());

        let server_name = ServerName::try_from("mumble.example.com".to_owned()).unwrap();
        let _conn = ClientConnection::new(Arc::new(cfg), server_name)
            .expect("ClientConnection initializes");

        assert!(resolver.has_certs_calls.load(Ordering::SeqCst) >= 2);
        assert!(resolver.only_raw_pk_calls.load(Ordering::SeqCst) >= 1);
    }

    #[test]
    fn build_client_config_sni_toggle_controls_client_hello() {
        let host = "sni-toggle.emumble.test";
        let needle = host.as_bytes();

        let with_sni = TofuTlsConfig::new(Arc::new(RecordingVerifier::default()))
            .with_sni(true)
            .build()
            .expect("sni=true config builds");
        let mut conn_on = ClientConnection::new(
            Arc::new(with_sni),
            ServerName::try_from(host.to_owned()).unwrap(),
        )
        .expect("conn with sni");
        let mut buf_on = Vec::new();
        conn_on.write_tls(&mut buf_on).unwrap();
        assert!(
            buf_on.windows(needle.len()).any(|w| w == needle),
            "expected SNI hostname in ClientHello when enable_sni=true"
        );

        let without_sni = TofuTlsConfig::new(Arc::new(RecordingVerifier::default()))
            .with_sni(false)
            .build()
            .expect("sni=false config builds");
        let mut conn_off = ClientConnection::new(
            Arc::new(without_sni),
            ServerName::try_from(host.to_owned()).unwrap(),
        )
        .expect("conn without sni");
        let mut buf_off = Vec::new();
        conn_off.write_tls(&mut buf_off).unwrap();
        assert!(
            !buf_off.windows(needle.len()).any(|w| w == needle),
            "did not expect SNI hostname in ClientHello when enable_sni=false"
        );
    }

    #[test]
    fn build_client_config_with_client_auth_cert_rejects_invalid_der() {
        let verifier = Arc::new(RecordingVerifier::default());
        let bad_certs = vec![CertificateDer::from(vec![0x30, 0x00])];
        let bad_key = PrivateKeyDer::Pkcs8(vec![0x30, 0x00].into());
        let err = build_client_config_with_client_auth_cert(verifier, bad_certs, bad_key)
            .expect_err("invalid DER must fail");
        assert!(matches!(err, TlsConfigError::ClientAuthCert(_)));
        assert!(err.source().is_some());
        let core_err: EmumbleError = err.into();
        assert!(matches!(core_err, EmumbleError::Protocol(_)));
    }

    #[test]
    fn server_name_from_endpoint_handles_dns_ipv4_ipv6_and_invalid_dns() {
        let dns = ServerEndpointKey::new("Mumble.Example.COM", 64738).unwrap();
        assert_eq!(
            server_name_from_endpoint(&dns).unwrap(),
            ServerName::try_from("mumble.example.com".to_owned()).unwrap()
        );

        let ipv4 = ServerEndpointKey::new("127.0.0.1", 64738).unwrap();
        assert!(matches!(
            server_name_from_endpoint(&ipv4).unwrap(),
            ServerName::IpAddress(_)
        ));

        let ipv6 = ServerEndpointKey::new("[::1]", 64738).unwrap();
        assert_eq!(
            server_name_from_endpoint(&ipv6).unwrap(),
            ServerName::IpAddress(Ipv6Addr::LOCALHOST.into())
        );

        let ipv6_norm = ServerEndpointKey::new("[2001:0DB8::1]", 64738).unwrap();
        assert_eq!(
            server_name_from_endpoint(&ipv6_norm).unwrap(),
            ServerName::IpAddress("2001:db8::1".parse::<Ipv6Addr>().unwrap().into())
        );

        let invalid = ServerEndpointKey::new("bad!host", 64738).unwrap();
        let err = server_name_from_endpoint(&invalid).expect_err("invalid DNS must fail");
        assert!(matches!(err, TlsConfigError::InvalidServerName { .. }));
    }
}
