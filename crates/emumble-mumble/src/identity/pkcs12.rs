//! PKCS#12 (`.p12` / `.pfx`) parsing and export via `p12-keystore`.

use p12_keystore::{
    Certificate as P12Certificate, KeyStore, KeyStoreEntry, Pkcs12Archive, Pkcs12ImportPolicy,
    PrivateKey as P12PrivateKey, PrivateKeyChain,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha1::{Digest, Sha1};

use super::IdentityError;
use super::pkcs8_wrap::to_pkcs8_der;

/// Parses a PKCS#12 container into `(chain, private_key)`.
///
/// When `passphrase` is `None`, the empty passphrase `""` is tried automatically (both
/// RFC 7292 NULL-terminated and zero-length empty forms) for legacy Mumble desktop interop.
pub(crate) fn parse_pkcs12_bundle(
    bytes: &[u8],
    passphrase: Option<&str>,
) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>), IdentityError> {
    if bytes.is_empty() {
        return Err(IdentityError::EmptyInput);
    }
    let normalized = passphrase.unwrap_or("");
    decode_with_password(bytes, normalized)
}

fn decode_with_password(
    bytes: &[u8],
    password: &str,
) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>), IdentityError> {
    let keystore = KeyStore::from_pkcs12(bytes, password, Pkcs12ImportPolicy::Strict)
        .map_err(|err| IdentityError::Pkcs12(err.to_string()))?;

    if let Some((_, chain)) = keystore.private_key_chain()
        && !chain.certs().is_empty()
    {
        let certs = chain
            .certs()
            .iter()
            .map(|c| CertificateDer::from(c.as_der().to_vec()))
            .collect();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(chain.key().as_der().to_vec()));
        return Ok((certs, key));
    }

    // Legacy PKCS#12 bundles may omit localKeyId links; fall back to raw archive bags.
    let archive = Pkcs12Archive::from_pkcs12(bytes, password)
        .map_err(|err| IdentityError::Pkcs12(err.to_string()))?;
    let key_bag = archive
        .keys
        .first()
        .ok_or(IdentityError::MissingPrivateKey)?;
    if archive.certs.is_empty() {
        return Err(IdentityError::MissingCertificate);
    }
    let certs = archive
        .certs
        .iter()
        .map(|bag| CertificateDer::from(bag.cert.as_der().to_vec()))
        .collect();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_bag.key.as_der().to_vec()));
    Ok((certs, key))
}

/// Exports a certificate chain and private key as a PKCS#12 (`.p12`) container.
pub fn export_pkcs12_bundle(
    chain: &[CertificateDer<'_>],
    key: &PrivateKeyDer<'_>,
    alias: Option<&str>,
    passphrase: Option<&str>,
) -> Result<Vec<u8>, IdentityError> {
    if chain.is_empty() {
        return Err(IdentityError::MissingCertificate);
    }

    let pkcs8_der = to_pkcs8_der(key, Some(chain[0].as_ref()))?;
    let p12_key = P12PrivateKey::from_der(&pkcs8_der)
        .map_err(|err| IdentityError::Pkcs12(err.to_string()))?;

    let mut p12_certs = Vec::with_capacity(chain.len());
    for cert in chain {
        let parsed = P12Certificate::from_der(cert.as_ref())
            .map_err(|err| IdentityError::Pkcs12(err.to_string()))?;
        p12_certs.push(parsed);
    }

    let local_key_id = Sha1::digest(chain[0].as_ref()).to_vec();
    let entry_alias = alias
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("emumble-identity");

    let mut keystore = KeyStore::new();
    keystore.add_entry(
        entry_alias,
        KeyStoreEntry::PrivateKeyChain(PrivateKeyChain::new(local_key_id, p12_key, p12_certs)),
    );

    keystore
        .writer(passphrase.unwrap_or(""))
        .write()
        .map_err(|err| IdentityError::Pkcs12(err.to_string()))
}
