//! PEM parsing and export helpers for client TLS identities.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

use super::IdentityError;

/// Parses a PEM bundle containing one or more X.509 certificates and one private key.
pub(crate) fn parse_pem_bundle(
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
