//! Client certificate identity generation, PEM/PKCS#12 loading, and export helpers.

mod generate;
mod pkcs12;
#[cfg(test)]
mod tests;

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use emumble_core::error::EmumbleError;
use mumble_client_protocol::ClientIdentity;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::sign::CertifiedKey;
use thiserror::Error;
use x509_parser::prelude::{FromDer, X509Certificate};

use crate::tls::cert_parse::cert_der_hashes;
use crate::tls::default_crypto_provider;
use crate::traits::MumbleError;

pub use generate::{ClientKeyAlgorithm, GeneratedClientIdentity, generate_self_signed_identity};
pub use pkcs12::export_pkcs12_bundle;

/// Supported container encodings for loading client identities.
pub type IdentityFormat = emumble_core::config::IdentityFormat;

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

/// Validated client certificate chain, private key, and leaf X.509 metadata ready for TLS auth.
pub struct LoadedClientIdentity {
    pub chain: Vec<CertificateDer<'static>>,
    pub key: PrivateKeyDer<'static>,
    pub common_name: Option<String>,
    pub leaf_sha1_hex: String,
    pub leaf_sha256_hex: String,
}

impl Clone for LoadedClientIdentity {
    fn clone(&self) -> Self {
        Self {
            chain: self.chain.clone(),
            key: self.key.clone_key(),
            common_name: self.common_name.clone(),
            leaf_sha1_hex: self.leaf_sha1_hex.clone(),
            leaf_sha256_hex: self.leaf_sha256_hex.clone(),
        }
    }
}

impl fmt::Debug for LoadedClientIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoadedClientIdentity")
            .field("chain_len", &self.chain.len())
            .field("common_name", &self.common_name)
            .field("leaf_sha1_hex", &self.leaf_sha1_hex)
            .field("leaf_sha256_hex", &self.leaf_sha256_hex)
            .field("key", &"[REDACTED]")
            .finish()
    }
}

impl LoadedClientIdentity {
    /// Returns cloned `(chain, key)` for `rustls` client certificate configuration.
    pub fn to_tls_parts(&self) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
        (self.chain.clone(), self.key.clone_key())
    }

    /// Consumes `self` into `(chain, key)` for `rustls` client certificate configuration.
    pub fn into_tls_parts(self) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
        (self.chain, self.key)
    }

    /// Returns a cloned `mumble_client_protocol::ClientIdentity`.
    pub fn to_client_identity(&self) -> ClientIdentity {
        let (chain, key) = self.to_tls_parts();
        ClientIdentity { chain, key }
    }

    /// Consumes `self` into a `mumble_client_protocol::ClientIdentity`.
    pub fn into_client_identity(self) -> ClientIdentity {
        ClientIdentity {
            chain: self.chain,
            key: self.key,
        }
    }

    /// Exports the loaded identity as a combined PEM bundle.
    pub fn export_pem_bundle(&self) -> Result<Vec<u8>, IdentityError> {
        export_pem_bundle(&self.chain, &self.key)
    }

    /// Exports the loaded identity as a PKCS#12 container encrypted with `passphrase`.
    pub fn export_pkcs12_bundle(&self, passphrase: Option<&str>) -> Result<Vec<u8>, IdentityError> {
        export_pkcs12_bundle(
            &self.chain,
            &self.key,
            self.common_name.as_deref(),
            passphrase,
        )
    }
}

/// Loads, parses, and validates a client TLS identity from `.pem` or `.p12`/`.pfx` bytes.
///
/// Always computes `leaf_sha1_hex` and `leaf_sha256_hex` over the leaf X.509 DER (`chain[0]`)
/// so hashes match Mumble's `UserState.cert_hash` and remain invariant across container formats.
pub fn load_identity_for_tls(
    bytes: &[u8],
    format: IdentityFormat,
    passphrase: Option<&str>,
) -> Result<LoadedClientIdentity, IdentityError> {
    let (chain, key) = match format {
        IdentityFormat::Pem => parse_pem_bundle(bytes)?,
        IdentityFormat::Pkcs12 => pkcs12::parse_pkcs12_bundle(bytes, passphrase)?,
    };

    let leaf_der = chain
        .first()
        .ok_or(IdentityError::MissingCertificate)?
        .as_ref();
    let (rem, x509) = X509Certificate::from_der(leaf_der)
        .map_err(|err| IdentityError::X509Parse(err.to_string()))?;
    if !rem.is_empty() {
        return Err(IdentityError::X509Parse(
            "unexpected trailing bytes in leaf certificate".to_owned(),
        ));
    }

    let common_name = x509
        .subject()
        .iter_common_name()
        .next()
        .and_then(|cn| cn.as_str().ok())
        .map(str::to_owned);
    let (leaf_sha256_hex, leaf_sha1_hex) = cert_der_hashes(leaf_der);

    // Verify private key parses with aws-lc-rs and matches the leaf certificate public key.
    CertifiedKey::from_der(chain.clone(), key.clone_key(), &default_crypto_provider())
        .map_err(|err| IdentityError::KeyCertMismatch(err.to_string()))?;

    Ok(LoadedClientIdentity {
        chain,
        key,
        common_name,
        leaf_sha1_hex,
        leaf_sha256_hex,
    })
}

/// Parses a PEM bundle containing one or more X.509 certificates and one private key.
fn parse_pem_bundle(
    bytes: &[u8],
) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>), IdentityError> {
    if bytes.is_empty() {
        return Err(IdentityError::EmptyInput);
    }

    let mut chain = Vec::new();
    for item in CertificateDer::pem_slice_iter(bytes) {
        let cert = item.map_err(|err| IdentityError::Pem(err.to_string()))?;
        chain.push(cert);
    }
    if chain.is_empty() {
        return Err(IdentityError::MissingCertificate);
    }

    let key = PrivateKeyDer::from_pem_slice(bytes).map_err(|err| match err {
        rustls::pki_types::pem::Error::NoItemsFound => IdentityError::MissingPrivateKey,
        other => IdentityError::Pem(other.to_string()),
    })?;

    Ok((chain, key))
}

/// Encodes a certificate chain and private key into a combined PEM bundle.
pub fn export_pem_bundle(
    chain: &[CertificateDer<'_>],
    key: &PrivateKeyDer<'_>,
) -> Result<Vec<u8>, IdentityError> {
    if chain.is_empty() {
        return Err(IdentityError::MissingCertificate);
    }

    let mut out = String::new();
    for cert in chain {
        push_pem_block(&mut out, "CERTIFICATE", cert.as_ref());
    }
    let (label, key_der) = match key {
        PrivateKeyDer::Pkcs8(k) => ("PRIVATE KEY", k.secret_pkcs8_der()),
        PrivateKeyDer::Pkcs1(k) => ("RSA PRIVATE KEY", k.secret_pkcs1_der()),
        PrivateKeyDer::Sec1(k) => ("EC PRIVATE KEY", k.secret_sec1_der()),
        _ => {
            return Err(IdentityError::Pem(
                "unsupported private key format for PEM export".to_owned(),
            ));
        }
    };
    push_pem_block(&mut out, label, key_der);
    Ok(out.into_bytes())
}

fn push_pem_block(out: &mut String, label: &str, der: &[u8]) {
    let encoded = STANDARD.encode(der);
    out.push_str("-----BEGIN ");
    out.push_str(label);
    out.push_str("-----\n");
    for chunk in encoded.as_bytes().chunks(64) {
        if let Ok(line) = std::str::from_utf8(chunk) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str("-----END ");
    out.push_str(label);
    out.push_str("-----\n");
}
