use super::ConfigStore;
use crate::config::{TofuCertStore, TofuLookup, TrustedServerCert};
use crate::error::{EmumbleError, Result};
use crate::ids::ServerEndpointKey;

// -----------------------------------------------------------------------
// TOFU Trusted Server Certificates (F13)
// -----------------------------------------------------------------------

impl ConfigStore {
    pub fn trusted_certs(&self) -> &TofuCertStore {
        &self.trusted_certs
    }

    pub fn trusted_cert(&self, endpoint: &ServerEndpointKey) -> Option<&TrustedServerCert> {
        self.trusted_certs.get(endpoint)
    }

    /// Pure read-only TOFU fingerprint check.
    pub fn lookup_trusted_cert(
        &self,
        endpoint: &ServerEndpointKey,
        actual_sha256: &str,
    ) -> Result<TofuLookup> {
        self.trusted_certs.lookup(endpoint, actual_sha256)
    }

    /// Verifies a presented certificate SHA-256 fingerprint.
    ///
    /// If the fingerprint matches, advances `last_seen_unix` to the current UTC
    /// Unix timestamp while preserving `first_seen_unix`. Never mutates `Unknown`
    /// or `Mismatch` entries.
    pub fn verify_trusted_cert(
        &mut self,
        endpoint: &ServerEndpointKey,
        actual_sha256: &str,
    ) -> Result<TofuLookup> {
        match self.trusted_certs.lookup(endpoint, actual_sha256)? {
            TofuLookup::Matched(_) => {
                let now = current_unix_timestamp();
                self.trusted_certs.touch_last_seen(endpoint, now)?;
                let updated =
                    self.trusted_certs.get(endpoint).cloned().ok_or_else(|| {
                        EmumbleError::not_found(format!("trusted cert '{endpoint}'"))
                    })?;
                Ok(TofuLookup::Matched(updated))
            }
            other => Ok(other),
        }
    }

    /// Pins a newly trusted server certificate; refuses to overwrite a mismatch.
    pub fn trust_server_cert(
        &mut self,
        endpoint: ServerEndpointKey,
        cert: TrustedServerCert,
    ) -> Result<()> {
        self.trusted_certs.trust_new(endpoint, cert)
    }

    pub fn touch_trusted_cert(
        &mut self,
        endpoint: &ServerEndpointKey,
        seen_at_unix: i64,
    ) -> Result<()> {
        self.trusted_certs.touch_last_seen(endpoint, seen_at_unix)
    }

    pub fn replace_trusted_cert(
        &mut self,
        endpoint: ServerEndpointKey,
        cert: TrustedServerCert,
    ) -> Result<Option<TrustedServerCert>> {
        self.trusted_certs.replace_trusted(endpoint, cert)
    }

    pub fn remove_trusted_cert(
        &mut self,
        endpoint: &ServerEndpointKey,
    ) -> Option<TrustedServerCert> {
        self.trusted_certs.remove(endpoint)
    }
}

fn current_unix_timestamp() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}
