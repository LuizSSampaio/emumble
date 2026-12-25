//! Client certificate identity generation, PEM/PKCS#12 loading, and export helpers.

mod generate;
mod load;
mod pem;
mod pkcs12;
mod pkcs8_wrap;
#[cfg(test)]
mod tests;

use emumble_core::error::EmumbleError;
use thiserror::Error;

use crate::traits::MumbleError;

pub use generate::{ClientKeyAlgorithm, GeneratedClientIdentity, generate_self_signed_identity};
pub use load::{IdentityFormat, LoadedClientIdentity, load_identity_for_tls};
pub use pem::export_pem_bundle;
pub use pkcs12::export_pkcs12_bundle;

/// Errors raised while generating, loading, or exporting client certificate identities.
#[derive(Debug, Error)]
pub enum IdentityError {
    #[error("client certificate common name must be non-empty and free of control characters")]
    InvalidCommonName,

    #[error("identity input payload is empty")]
    EmptyInput,

    #[error("identity bundle contains no X.509 certificate")]
    MissingCertificate,

    #[error("identity bundle contains no private key")]
    MissingPrivateKey,

    #[error("failed to parse X.509 certificate in identity bundle: {0}")]
    X509Parse(String),

    #[error("private key does not match leaf certificate or is unsupported: {0}")]
    KeyCertMismatch(String),

    #[error("failed to parse or encode PEM identity bundle: {0}")]
    Pem(String),

    #[error("failed to parse or encode PKCS#12 identity bundle: {0}")]
    Pkcs12(String),

    #[error("failed to generate client certificate identity: {0}")]
    CertGeneration(String),
}

impl From<IdentityError> for EmumbleError {
    fn from(err: IdentityError) -> Self {
        Self::Protocol(err.to_string())
    }
}

impl From<IdentityError> for MumbleError {
    fn from(err: IdentityError) -> Self {
        Self::InvalidRequest(err.to_string())
    }
}
