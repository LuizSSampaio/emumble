//! X.509 certificate metadata and fingerprint extraction for TOFU verification.

use std::net::{Ipv4Addr, Ipv6Addr};

use emumble_core::error::EmumbleError;
use emumble_core::events::TrustedServerCertSummary;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use thiserror::Error;
use x509_parser::extensions::GeneralName;
use x509_parser::prelude::{FromDer, X509Certificate};

use crate::traits::MumbleError;

/// Errors raised while parsing an X.509 DER certificate.
#[derive(Debug, Error)]
pub enum TlsCertParseError {
    #[error("X.509 certificate DER payload is empty")]
    EmptyDer,

    #[error("failed to parse X.509 certificate DER: {0}")]
    InvalidDer(String),

    #[error("unexpected trailing bytes after X.509 certificate DER")]
    TrailingBytes,
}

impl From<TlsCertParseError> for EmumbleError {
    fn from(err: TlsCertParseError) -> Self {
        Self::Protocol(err.to_string())
    }
}

impl From<TlsCertParseError> for MumbleError {
    fn from(err: TlsCertParseError) -> Self {
        Self::InvalidRequest(err.to_string())
    }
}

/// Parsed leaf X.509 certificate metadata and cryptographic fingerprints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedCertDetails {
    pub sha256_hex: String,
    pub sha1_hex: String,
    pub subject: Option<String>,
    pub issuer: Option<String>,
    pub san: Vec<String>,
    pub valid_from: Option<String>,
    pub valid_until: Option<String>,
}

impl ParsedCertDetails {
    /// Projects parsed details into the 6-field [`TrustedServerCertSummary`] DTO.
    pub fn to_summary(&self) -> TrustedServerCertSummary {
        TrustedServerCertSummary {
            sha256_hex: self.sha256_hex.clone(),
            sha1_hex: Some(self.sha1_hex.clone()),
            subject: self.subject.clone(),
            issuer: self.issuer.clone(),
            valid_from: self.valid_from.clone(),
            valid_until: self.valid_until.clone(),
        }
    }
}

/// Computes lowercase hex SHA-256 and SHA-1 digests over raw DER bytes.
pub(crate) fn cert_der_hashes(der: &[u8]) -> (String, String) {
    (
        encode_lower_hex(&Sha256::digest(der)),
        encode_lower_hex(&Sha1::digest(der)),
    )
}

/// Extracts fingerprints, subject/issuer, SAN entries, and validity timestamps from leaf DER.
pub fn extract_cert_details(der: &[u8]) -> Result<ParsedCertDetails, TlsCertParseError> {
    if der.is_empty() {
        return Err(TlsCertParseError::EmptyDer);
    }
    let (rem, cert) = X509Certificate::from_der(der)
        .map_err(|err| TlsCertParseError::InvalidDer(err.to_string()))?;
    if !rem.is_empty() {
        return Err(TlsCertParseError::TrailingBytes);
    }

    let (sha256_hex, sha1_hex) = cert_der_hashes(der);
    let subject = non_empty_string(cert.subject().to_string());
    let issuer = non_empty_string(cert.issuer().to_string());
    let san = extract_san_entries(&cert)?;
    let validity = cert.validity();
    let valid_from = Some(
        validity
            .not_before
            .to_rfc2822()
            .unwrap_or_else(|_| validity.not_before.to_string()),
    );
    let valid_until = Some(
        validity
            .not_after
            .to_rfc2822()
            .unwrap_or_else(|_| validity.not_after.to_string()),
    );

    Ok(ParsedCertDetails {
        sha256_hex,
        sha1_hex,
        subject,
        issuer,
        san,
        valid_from,
        valid_until,
    })
}

fn non_empty_string(value: String) -> Option<String> {
    if value.trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

fn extract_san_entries(cert: &X509Certificate<'_>) -> Result<Vec<String>, TlsCertParseError> {
    let san_ext = cert
        .subject_alternative_name()
        .map_err(|err| TlsCertParseError::InvalidDer(err.to_string()))?;
    let Some(ext) = san_ext else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::with_capacity(ext.value.general_names.len());
    for name in &ext.value.general_names {
        match name {
            GeneralName::DNSName(dns) => entries.push(format!("DNS:{dns}")),
            GeneralName::IPAddress(bytes) => entries.push(format_san_ip(bytes)),
            GeneralName::URI(uri) => entries.push(format!("URI:{uri}")),
            GeneralName::RFC822Name(email) => entries.push(format!("EMAIL:{email}")),
            _ => {}
        }
    }
    Ok(entries)
}

fn format_san_ip(octets: &[u8]) -> String {
    if let Ok(v4) = <[u8; 4]>::try_from(octets) {
        format!("IP:{}", Ipv4Addr::from(v4))
    } else if let Ok(v6) = <[u8; 16]>::try_from(octets) {
        format!("IP:{}", Ipv6Addr::from(v6))
    } else {
        format!("IP:{}", encode_lower_hex(octets))
    }
}

pub(crate) fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
