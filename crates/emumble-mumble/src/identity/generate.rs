//! Self-signed client certificate generation via `rcgen` (`aws_lc_rs` + `pem`).

use std::fmt;

use emumble_core::events::ClientCertAlgorithmDto;
use mumble_client_protocol::ClientIdentity;
use rcgen::{
    CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, KeyPair,
    KeyUsagePurpose, PKCS_ECDSA_P256_SHA256, PKCS_RSA_SHA256, RsaKeySize,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use time::{Duration, OffsetDateTime};

use super::IdentityError;
use super::pem::export_pem_bundle;
use super::pkcs12::export_pkcs12_bundle;
use crate::tls::cert_parse::cert_der_hashes;

/// Supported asymmetric key algorithms for generated Mumble client certificates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClientKeyAlgorithm {
    EcdsaP256,
    Rsa2048,
}

impl From<ClientCertAlgorithmDto> for ClientKeyAlgorithm {
    fn from(dto: ClientCertAlgorithmDto) -> Self {
        match dto {
            ClientCertAlgorithmDto::EcdsaP256 => Self::EcdsaP256,
            ClientCertAlgorithmDto::Rsa2048 => Self::Rsa2048,
        }
    }
}

impl From<ClientKeyAlgorithm> for ClientCertAlgorithmDto {
    fn from(alg: ClientKeyAlgorithm) -> Self {
        match alg {
            ClientKeyAlgorithm::EcdsaP256 => Self::EcdsaP256,
            ClientKeyAlgorithm::Rsa2048 => Self::Rsa2048,
        }
    }
}

/// Newly generated self-signed client identity with PEM, optional PKCS#12, and leaf DER hashes.
pub struct GeneratedClientIdentity {
    pub common_name: String,
    pub algorithm: ClientKeyAlgorithm,
    pub pem_bundle: Vec<u8>,
    pub pkcs12_bundle: Option<Vec<u8>>,
    pub leaf_sha1_hex: String,
    pub leaf_sha256_hex: String,
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
}

impl fmt::Debug for GeneratedClientIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeneratedClientIdentity")
            .field("common_name", &self.common_name)
            .field("algorithm", &self.algorithm)
            .field("leaf_sha1_hex", &self.leaf_sha1_hex)
            .field("leaf_sha256_hex", &self.leaf_sha256_hex)
            .field("pem_bundle", &"[REDACTED]")
            .field(
                "pkcs12_bundle",
                &self.pkcs12_bundle.as_ref().map(|_| "[REDACTED]"),
            )
            .field("key", &"[REDACTED]")
            .finish()
    }
}

impl GeneratedClientIdentity {
    /// Returns cloned `(chain, key)` ready for `rustls` client authentication.
    pub fn to_tls_parts(&self) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
        (self.chain.clone(), self.key.clone_key())
    }

    /// Returns a cloned `mumble_client_protocol::ClientIdentity`.
    pub fn to_client_identity(&self) -> ClientIdentity {
        let (chain, key) = self.to_tls_parts();
        ClientIdentity { chain, key }
    }

    /// Exports a PKCS#12 bundle for this generated identity using `passphrase`.
    pub fn export_pkcs12(&self, passphrase: Option<&str>) -> Result<Vec<u8>, IdentityError> {
        export_pkcs12_bundle(&self.chain, &self.key, Some(&self.common_name), passphrase)
    }
}

/// Generates a self-signed X.509 client certificate and keypair for Mumble authentication.
///
/// Always produces `pem_bundle` and leaf DER fingerprints (`leaf_sha1_hex` matching Mumble's
/// `UserState.cert_hash` and `leaf_sha256_hex`). When `passphrase` is `Some(_)`, also produces
/// `pkcs12_bundle`.
pub fn generate_self_signed_identity(
    common_name: &str,
    algorithm: ClientKeyAlgorithm,
    passphrase: Option<&str>,
) -> Result<GeneratedClientIdentity, IdentityError> {
    if common_name.chars().any(char::is_control) {
        return Err(IdentityError::InvalidCommonName);
    }
    let trimmed_cn = common_name.trim();
    if trimmed_cn.is_empty() {
        return Err(IdentityError::InvalidCommonName);
    }

    let key_pair = match algorithm {
        ClientKeyAlgorithm::EcdsaP256 => KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
            .map_err(|err| IdentityError::CertGeneration(err.to_string()))?,
        ClientKeyAlgorithm::Rsa2048 => {
            KeyPair::generate_rsa_for(&PKCS_RSA_SHA256, RsaKeySize::_2048)
                .map_err(|err| IdentityError::CertGeneration(err.to_string()))?
        }
    };

    let now = OffsetDateTime::now_utc();
    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, trimmed_cn);
    params.distinguished_name = dn;
    params.not_before = now - Duration::days(1);
    params.not_after = now + Duration::days(3650);
    params.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyEncipherment,
    ];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];

    let cert = params
        .self_signed(&key_pair)
        .map_err(|err| IdentityError::CertGeneration(err.to_string()))?;

    let leaf_der = cert.der().clone();
    let (leaf_sha256_hex, leaf_sha1_hex) = cert_der_hashes(leaf_der.as_ref());
    let chain = vec![leaf_der];
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_pair.serialize_der()));

    let pem_bundle = export_pem_bundle(&chain, &key)?;
    let pkcs12_bundle = match passphrase {
        Some(pass) => Some(export_pkcs12_bundle(
            &chain,
            &key,
            Some(trimmed_cn),
            Some(pass),
        )?),
        None => None,
    };

    Ok(GeneratedClientIdentity {
        common_name: trimmed_cn.to_owned(),
        algorithm,
        pem_bundle,
        pkcs12_bundle,
        leaf_sha1_hex,
        leaf_sha256_hex,
        chain,
        key,
    })
}
