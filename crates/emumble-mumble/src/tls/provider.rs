//! `rustls` crypto provider errors, initialization, and validation helpers.

use emumble_core::error::EmumbleError;
use rustls::ProtocolVersion;
use rustls::crypto::{CryptoProvider, aws_lc_rs};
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
