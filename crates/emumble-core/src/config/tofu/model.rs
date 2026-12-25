use serde::{Deserialize, Serialize};

use super::fingerprint::{normalize_sha1_hex, normalize_sha256_hex};
use crate::error::{EmumbleError, Result};
use crate::events::TrustedServerCertSummary;

/// Pinned TOFU certificate record for a normalized `(host, port)` server endpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawTrustedServerCert")]
pub struct TrustedServerCert {
    pub sha256_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<String>,
    #[serde(default)]
    pub first_seen_unix: i64,
    #[serde(default)]
    pub last_seen_unix: i64,
}

#[derive(Deserialize)]
struct RawTrustedServerCert {
    sha256_hex: String,
    #[serde(default)]
    sha1_hex: Option<String>,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    issuer: Option<String>,
    #[serde(default)]
    valid_from: Option<String>,
    #[serde(default)]
    valid_until: Option<String>,
    #[serde(default)]
    first_seen_unix: i64,
    #[serde(default)]
    last_seen_unix: i64,
}

impl TryFrom<RawTrustedServerCert> for TrustedServerCert {
    type Error = EmumbleError;

    fn try_from(raw: RawTrustedServerCert) -> Result<Self> {
        let sha256_hex = normalize_sha256_hex(&raw.sha256_hex)?;
        let sha1_hex = raw
            .sha1_hex
            .as_deref()
            .map(normalize_sha1_hex)
            .transpose()?;
        Ok(Self {
            sha256_hex,
            sha1_hex,
            subject: raw.subject,
            issuer: raw.issuer,
            valid_from: raw.valid_from,
            valid_until: raw.valid_until,
            first_seen_unix: raw.first_seen_unix,
            last_seen_unix: raw.last_seen_unix,
        })
    }
}

impl TrustedServerCert {
    /// Constructs a validated certificate record with `first_seen_unix = last_seen_unix = now_unix`.
    pub fn new(
        sha256_hex: &str,
        sha1_hex: Option<&str>,
        subject: Option<String>,
        issuer: Option<String>,
        valid_from: Option<String>,
        valid_until: Option<String>,
        now_unix: i64,
    ) -> Result<Self> {
        Ok(Self {
            sha256_hex: normalize_sha256_hex(sha256_hex)?,
            sha1_hex: sha1_hex.map(normalize_sha1_hex).transpose()?,
            subject,
            issuer,
            valid_from,
            valid_until,
            first_seen_unix: now_unix,
            last_seen_unix: now_unix,
        })
    }

    /// Converts an event-bus [`TrustedServerCertSummary`] into a validated pinned cert record.
    pub fn from_summary(summary: &TrustedServerCertSummary, now_unix: i64) -> Result<Self> {
        Self::new(
            &summary.sha256_hex,
            summary.sha1_hex.as_deref(),
            summary.subject.clone(),
            summary.issuer.clone(),
            summary.valid_from.clone(),
            summary.valid_until.clone(),
            now_unix,
        )
    }

    /// Projects this pinned record into a lightweight [`TrustedServerCertSummary`].
    pub fn to_summary(&self) -> TrustedServerCertSummary {
        TrustedServerCertSummary {
            sha256_hex: self.sha256_hex.clone(),
            sha1_hex: self.sha1_hex.clone(),
            subject: self.subject.clone(),
            issuer: self.issuer.clone(),
            valid_from: self.valid_from.clone(),
            valid_until: self.valid_until.clone(),
        }
    }

    pub(super) fn normalized(&self) -> Result<Self> {
        Ok(Self {
            sha256_hex: normalize_sha256_hex(&self.sha256_hex)?,
            sha1_hex: self
                .sha1_hex
                .as_deref()
                .map(normalize_sha1_hex)
                .transpose()?,
            subject: self.subject.clone(),
            issuer: self.issuer.clone(),
            valid_from: self.valid_from.clone(),
            valid_until: self.valid_until.clone(),
            first_seen_unix: self.first_seen_unix,
            last_seen_unix: self.last_seen_unix,
        })
    }
}

/// Result of checking a presented server certificate fingerprint against [`TofuCertStore`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TofuLookup {
    Unknown,
    Matched(TrustedServerCert),
    Mismatch {
        expected: TrustedServerCert,
        actual_sha256: String,
    },
}
