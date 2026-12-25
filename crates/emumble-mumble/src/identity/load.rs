//! Client TLS identity loading and conversion helpers for `rustls` and `mumble-client-protocol`.

use std::fmt;

use emumble_core::config::IdentityFormat as CoreIdentityFormat;
use emumble_core::events::IdentityFormatDto;
use mumble_client_protocol::ClientIdentity;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::sign::CertifiedKey;
use x509_parser::prelude::{FromDer, X509Certificate};

use super::IdentityError;
use super::pem::{export_pem_bundle, parse_pem_bundle};
use super::pkcs12::{export_pkcs12_bundle, parse_pkcs12_bundle};
use crate::tls::cert_parse::cert_der_hashes;
use crate::tls::default_crypto_provider;

/// Supported container encodings for loading client identities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IdentityFormat {
    Pem,
    Pkcs12,
}

impl From<CoreIdentityFormat> for IdentityFormat {
    fn from(fmt: CoreIdentityFormat) -> Self {
        match fmt {
            CoreIdentityFormat::Pem => Self::Pem,
            CoreIdentityFormat::Pkcs12 => Self::Pkcs12,
        }
    }
}

impl From<IdentityFormat> for CoreIdentityFormat {
    fn from(fmt: IdentityFormat) -> Self {
        match fmt {
            IdentityFormat::Pem => Self::Pem,
            IdentityFormat::Pkcs12 => Self::Pkcs12,
        }
    }
}

impl From<IdentityFormatDto> for IdentityFormat {
    fn from(fmt: IdentityFormatDto) -> Self {
        match fmt {
            IdentityFormatDto::Pem => Self::Pem,
            IdentityFormatDto::Pkcs12 => Self::Pkcs12,
        }
    }
}

impl From<IdentityFormat> for IdentityFormatDto {
    fn from(fmt: IdentityFormat) -> Self {
        match fmt {
            IdentityFormat::Pem => Self::Pem,
            IdentityFormat::Pkcs12 => Self::Pkcs12,
        }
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
        IdentityFormat::Pkcs12 => parse_pkcs12_bundle(bytes, passphrase)?,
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
