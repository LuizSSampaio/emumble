//! `rustls` TLS configuration helpers standardized on the `aws-lc-rs` crypto provider.
//!
//! Workspace crates use `aws-lc-rs` rather than `ring` so Linux-to-MinGW Windows
//! cross-compilation (`x86_64-pc-windows-gnu`) builds cleanly with `nasm`.
//! No permissive `AcceptAllVerifier` is exported here; callers must inject a real TOFU
//! [`ServerCertVerifier`] implementation (wired in Phase 2, `#3`).

pub mod cert_parse;
mod client_config;
mod provider;
#[cfg(test)]
mod tests;
pub mod tofu;

pub use client_config::{
    TofuTlsConfig, build_client_config, build_client_config_with_client_auth_cert,
    server_name_from_endpoint,
};
pub use provider::{
    TlsConfigError, default_crypto_provider, install_crypto_provider, validate_provider,
};
pub use rustls::client::ResolvesClientCert;
pub use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
pub use rustls::crypto::CryptoProvider;
pub use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
pub use rustls::sign::CertifiedKey;
pub use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme};
