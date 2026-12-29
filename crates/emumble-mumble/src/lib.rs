//! Mumble protocol, TLS control channel, and voice transport boundary.
//!
//! Phase 1 provides the decoupled trait, DTO, non-blocking stub client, and `rustls`
//! (`aws-lc-rs`) TLS configuration contracts; Phase 2 adds [`LiveMumbleClient`] uniting
//! TOFU verification, client certificates, UDP server ping, session state mirror,
//! HTML sanitization, and OCB2-AES128 / Opus voice transport.

pub mod client;
pub mod html;
pub mod identity;
pub mod query;
pub mod session;
pub mod tls;
pub mod traits;
pub mod voice;

pub use client::{LiveMumbleClient, LiveMumbleConfig};
pub use html::{
    AutolinkPart, MAX_CHAT_IMAGE_BYTES, SUPPORTED_IMAGE_MIMES, autolink_text,
    contains_image_message, decode_image_data_uri, encode_image_data_uri, extract_image_sources,
    image_message_html, parse_sanitized_to_blocks, sanitize_and_parse, sanitize_mumble_html,
    sniff_image_mime,
};
pub use identity::{
    ClientKeyAlgorithm, GeneratedClientIdentity, IdentityError, IdentityFormat,
    LoadedClientIdentity, export_pem_bundle, export_pkcs12_bundle, generate_self_signed_identity,
    load_identity_for_tls,
};
pub use query::{QueryError, ping_server_udp};
pub use session::{EventTranslator, ServerStateMirror, SessionError, SessionPacketTap};
pub use tls::cert_parse::{ParsedCertDetails, TlsCertParseError, extract_cert_details};
pub use tls::tofu::{
    InMemoryTofuStore, PendingTofuSlot, SessionPinSet, TofuLookup, TofuServerCertVerifier,
    TofuTrustStore, build_protocol_cert_verifier,
};
pub use tls::{
    CertificateDer, CertifiedKey, ClientConfig, ClientConnection, CryptoProvider,
    DigitallySignedStruct, HandshakeSignatureValid, PrivateKeyDer, ResolvesClientCert,
    ServerCertVerified, ServerCertVerifier, ServerName, SignatureScheme, TlsConfigError,
    TofuTlsConfig, UnixTime, build_client_config, build_client_config_with_client_auth_cert,
    default_crypto_provider, install_crypto_provider, server_name_from_endpoint, validate_provider,
};
pub use traits::{
    BoxFuture, ClientIdentityProvider, MumbleClient, MumbleClientState, MumbleConnectRequest,
    MumbleError, MumbleSessionControl, NoopClientIdentityProvider, PendingTofuChallenge,
    ServerPingInfo, StubMumbleClient, TofuResolution,
};
pub use voice::{
    DEFAULT_JITTER_LATENCY_MS, JitterBufferPool, JitterConfig, LiveVoicePipeline,
    OPUS_SAMPLE_RATE_HZ, OpusVoiceChannels, SpeakerPcmFrame, VoiceError, VoicePipelineConfig,
};
