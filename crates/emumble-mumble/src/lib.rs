//! Mumble protocol, TLS control channel, and voice transport boundary.
//!
//! Phase 1 provides the decoupled trait, DTO, non-blocking stub client, and `rustls`
//! (`aws-lc-rs`) TLS configuration contracts; concrete `mumble-client-protocol`, TOFU
//! verification, client certificate loading, and voice transport land in Phase 2 (`#3`).

pub mod tls;
pub mod traits;

pub use tls::{
    CertificateDer, CertifiedKey, ClientConfig, ClientConnection, CryptoProvider,
    DigitallySignedStruct, HandshakeSignatureValid, PrivateKeyDer, ResolvesClientCert,
    ServerCertVerified, ServerCertVerifier, ServerName, SignatureScheme, TlsConfigError,
    TofuTlsConfig, UnixTime, build_client_config, build_client_config_with_client_auth_cert,
    default_crypto_provider, install_crypto_provider, server_name_from_endpoint, validate_provider,
};
pub use traits::{
    BoxFuture, MumbleClient, MumbleClientState, MumbleConnectRequest, MumbleError,
    PendingTofuChallenge, ServerPingInfo, StubMumbleClient, TofuResolution,
};
