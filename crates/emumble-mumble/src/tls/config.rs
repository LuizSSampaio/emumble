//! `rustls` crypto provider setup, validation, and `ClientConfig` builders for TOFU verification.

use std::fmt;
use std::sync::Arc;

use emumble_core::error::EmumbleError;
use emumble_core::ids::ServerEndpointKey;
use rustls::client::danger::ServerCertVerifier;
use rustls::client::{ResolvesClientCert, WantsClientCert};
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{ClientConfig, ConfigBuilder, ProtocolVersion};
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

fn build_tofu_client_config_inner(
    provider: Arc<CryptoProvider>,
    verifier: Arc<dyn ServerCertVerifier>,
) -> Result<ConfigBuilder<ClientConfig, WantsClientCert>, TlsConfigError> {
    validate_provider(&provider)?;
    Ok(ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(TlsConfigError::ProtocolVersions)?
        .dangerous()
        .with_custom_certificate_verifier(verifier))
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
        let builder = build_tofu_client_config_inner(self.provider, self.verifier)?;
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
    build_tofu_client_config_inner(Arc::new(default_crypto_provider()), tofu_verifier)?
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
