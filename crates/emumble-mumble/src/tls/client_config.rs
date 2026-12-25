//! `rustls::ClientConfig` builders and server-name conversion for TOFU verification.

use std::fmt;
use std::sync::Arc;

use emumble_core::ids::ServerEndpointKey;
use rustls::ClientConfig;
use rustls::client::ResolvesClientCert;
use rustls::client::danger::ServerCertVerifier;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};

use super::provider::{TlsConfigError, default_crypto_provider, validate_provider};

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
