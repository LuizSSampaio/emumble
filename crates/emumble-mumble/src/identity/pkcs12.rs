//! PKCS#12 (`.p12` / `.pfx`) parsing, export, and PKCS#8 `PrivateKeyInfo` DER wrapping.

use p12_keystore::{
    Certificate as P12Certificate, KeyStore, KeyStoreEntry, Pkcs12Archive, Pkcs12ImportPolicy,
    PrivateKey as P12PrivateKey, PrivateKeyChain,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha1::{Digest, Sha1};
use x509_parser::prelude::{FromDer, X509Certificate};

use super::IdentityError;

/// Parses a PKCS#12 container into `(chain, private_key)`.
///
/// When `passphrase` is `None`, the empty passphrase `""` is tried automatically (both
/// RFC 7292 NULL-terminated and zero-length empty forms) for legacy Mumble desktop interop.
pub(super) fn parse_pkcs12_bundle(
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

fn to_pkcs8_der(
    key: &PrivateKeyDer<'_>,
    leaf_cert_der: Option<&[u8]>,
) -> Result<Vec<u8>, IdentityError> {
    match key {
        PrivateKeyDer::Pkcs8(k) => Ok(k.secret_pkcs8_der().to_vec()),
        PrivateKeyDer::Pkcs1(k) => Ok(wrap_pkcs1_rsa_as_pkcs8(k.secret_pkcs1_der())),
        PrivateKeyDer::Sec1(k) => wrap_sec1_ec_as_pkcs8(k.secret_sec1_der(), leaf_cert_der),
        _ => Err(IdentityError::Pkcs12(
            "PKCS#12 export requires PKCS#8, PKCS#1 RSA, or SEC1 EC private key".to_owned(),
        )),
    }
}

fn wrap_pkcs1_rsa_as_pkcs8(pkcs1_der: &[u8]) -> Vec<u8> {
    // AlgorithmIdentifier(rsaEncryption 1.2.840.113549.1.1.1, NULL)
    const RSA_ALG_ID: &[u8] = &[
        0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
    ];
    wrap_private_key_info(RSA_ALG_ID, pkcs1_der)
}

fn wrap_sec1_ec_as_pkcs8(
    sec1_der: &[u8],
    leaf_cert_der: Option<&[u8]>,
) -> Result<Vec<u8>, IdentityError> {
    // id-ecPublicKey (1.2.840.10045.2.1)
    const EC_PUBLIC_KEY_OID_TLV: &[u8] = &[0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];

    let curve_oid_tlv = match extract_sec1_curve_oid_tlv(sec1_der)? {
        Some(oid_tlv) => oid_tlv,
        None => {
            let cert_der = leaf_cert_der.ok_or_else(|| {
                IdentityError::Pkcs12("SEC1 EC private key is missing curve parameters".to_owned())
            })?;
            extract_cert_ec_curve_oid_tlv(cert_der)?
        }
    };

    let mut alg_id = Vec::with_capacity(4 + EC_PUBLIC_KEY_OID_TLV.len() + curve_oid_tlv.len());
    alg_id.push(0x30);
    push_der_len(
        &mut alg_id,
        EC_PUBLIC_KEY_OID_TLV.len() + curve_oid_tlv.len(),
    );
    alg_id.extend_from_slice(EC_PUBLIC_KEY_OID_TLV);
    alg_id.extend_from_slice(&curve_oid_tlv);

    Ok(wrap_private_key_info(&alg_id, sec1_der))
}

fn wrap_private_key_info(alg_id_tlv: &[u8], inner_key_der: &[u8]) -> Vec<u8> {
    // RFC 5208 PrivateKeyInfo: SEQUENCE { INTEGER 0, AlgorithmIdentifier, OCTET STRING(key) }
    let mut inner = Vec::with_capacity(3 + alg_id_tlv.len() + 4 + inner_key_der.len());
    inner.extend_from_slice(&[0x02, 0x01, 0x00]); // version = 0
    inner.extend_from_slice(alg_id_tlv);
    inner.push(0x04); // OCTET STRING
    push_der_len(&mut inner, inner_key_der.len());
    inner.extend_from_slice(inner_key_der);

    let mut out = Vec::with_capacity(4 + inner.len());
    out.push(0x30); // SEQUENCE
    push_der_len(&mut out, inner.len());
    out.extend_from_slice(&inner);
    out
}

pub(super) struct DerTlv<'a> {
    pub(super) tag: u8,
    pub(super) raw: &'a [u8],
    pub(super) value: &'a [u8],
    pub(super) rest: &'a [u8],
}

fn extract_sec1_curve_oid_tlv(sec1_der: &[u8]) -> Result<Option<Vec<u8>>, IdentityError> {
    let seq = read_der_tlv(sec1_der)?;
    if seq.tag != 0x30 || !seq.rest.is_empty() {
        return Err(IdentityError::Pkcs12(
            "invalid SEC1 ECPrivateKey SEQUENCE".to_owned(),
        ));
    }

    let ver = read_der_tlv(seq.value)?;
    if ver.tag != 0x02 || ver.value != [0x01] {
        return Err(IdentityError::Pkcs12(
            "invalid SEC1 ECPrivateKey version".to_owned(),
        ));
    }

    let priv_key = read_der_tlv(ver.rest)?;
    if priv_key.tag != 0x04 || priv_key.value.is_empty() {
        return Err(IdentityError::Pkcs12(
            "invalid SEC1 ECPrivateKey octet string".to_owned(),
        ));
    }

    let mut cursor = priv_key.rest;
    let mut curve_oid_tlv = None;
    let mut seen_public_key = false;
    while !cursor.is_empty() {
        let field = read_der_tlv(cursor)?;
        cursor = field.rest;
        match field.tag {
            0xa0 if curve_oid_tlv.is_none() && !seen_public_key => {
                let oid = read_der_tlv(field.value)?;
                if oid.tag != 0x06 || oid.value.is_empty() || !oid.rest.is_empty() {
                    return Err(IdentityError::Pkcs12(
                        "invalid SEC1 ECParameters curve OID".to_owned(),
                    ));
                }
                curve_oid_tlv = Some(oid.raw.to_vec());
            }
            0xa1 if !seen_public_key => {
                let bit_str = read_der_tlv(field.value)?;
                if bit_str.tag != 0x03 || bit_str.value.is_empty() || !bit_str.rest.is_empty() {
                    return Err(IdentityError::Pkcs12(
                        "invalid SEC1 ECPrivateKey publicKey".to_owned(),
                    ));
                }
                seen_public_key = true;
            }
            _ => {
                return Err(IdentityError::Pkcs12(
                    "unexpected field in SEC1 ECPrivateKey".to_owned(),
                ));
            }
        }
    }

    Ok(curve_oid_tlv)
}

fn extract_cert_ec_curve_oid_tlv(leaf_cert_der: &[u8]) -> Result<Vec<u8>, IdentityError> {
    let (_, x509) = X509Certificate::from_der(leaf_cert_der)
        .map_err(|err| IdentityError::Pkcs12(err.to_string()))?;
    let alg = &x509.public_key().algorithm;
    if alg.algorithm.to_id_string() != "1.2.840.10045.2.1" {
        return Err(IdentityError::Pkcs12(
            "leaf certificate is not an EC public key for SEC1 private key".to_owned(),
        ));
    }
    let params = alg.parameters.as_ref().ok_or_else(|| {
        IdentityError::Pkcs12("leaf EC certificate is missing curve parameters".to_owned())
    })?;
    let oid = params
        .as_oid()
        .map_err(|err| IdentityError::Pkcs12(err.to_string()))?;
    let oid_bytes = oid.as_bytes();
    let mut tlv = Vec::with_capacity(4 + oid_bytes.len());
    tlv.push(0x06);
    push_der_len(&mut tlv, oid_bytes.len());
    tlv.extend_from_slice(oid_bytes);
    Ok(tlv)
}

pub(super) fn read_der_tlv(input: &[u8]) -> Result<DerTlv<'_>, IdentityError> {
    let (&tag, after_tag) = input
        .split_first()
        .ok_or_else(|| IdentityError::Pkcs12("truncated DER private key".to_owned()))?;
    let (&len_byte, after_len_byte) = after_tag
        .split_first()
        .ok_or_else(|| IdentityError::Pkcs12("truncated DER length".to_owned()))?;

    let (len, content_start) = if len_byte < 0x80 {
        (usize::from(len_byte), after_len_byte)
    } else {
        let num_octets = usize::from(len_byte & 0x7f);
        if num_octets == 0 || num_octets > std::mem::size_of::<usize>() {
            return Err(IdentityError::Pkcs12(
                "unsupported DER length encoding".to_owned(),
            ));
        }
        if after_len_byte.len() < num_octets {
            return Err(IdentityError::Pkcs12(
                "truncated DER length bytes".to_owned(),
            ));
        }
        let (len_bytes, rest) = after_len_byte.split_at(num_octets);
        if len_bytes[0] == 0 {
            return Err(IdentityError::Pkcs12(
                "non-canonical DER length encoding".to_owned(),
            ));
        }
        let mut len = 0usize;
        for &b in len_bytes {
            len = (len << 8) | usize::from(b);
        }
        if len < 0x80 {
            return Err(IdentityError::Pkcs12(
                "non-canonical DER length encoding".to_owned(),
            ));
        }
        (len, rest)
    };

    if content_start.len() < len {
        return Err(IdentityError::Pkcs12("truncated DER value".to_owned()));
    }
    let (value, rest) = content_start.split_at(len);
    let total_len = input.len() - rest.len();
    Ok(DerTlv {
        tag,
        raw: &input[..total_len],
        value,
        rest,
    })
}

fn push_der_len(buf: &mut Vec<u8>, len: usize) {
    if len < 0x80 {
        buf.push(len as u8);
    } else {
        let bytes = len.to_be_bytes();
        let first_nonzero = bytes
            .iter()
            .position(|&b| b != 0)
            .unwrap_or(bytes.len() - 1);
        let slice = &bytes[first_nonzero..];
        buf.push(0x80 | (slice.len() as u8));
        buf.extend_from_slice(slice);
    }
}
