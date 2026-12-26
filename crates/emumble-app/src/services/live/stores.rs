//! Persistent [`ConfigStore`]-backed TOFU trust store and client identity provider.

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use emumble_core::config::{TofuLookup as CoreTofuLookup, TrustedServerCert};
use emumble_core::{
    ConfigStore, EmumbleError, IdentityId, ServerEndpointKey, TrustedServerCertSummary,
};
use emumble_mumble::{
    ClientIdentityProvider, LoadedClientIdentity, TofuLookup, TofuTrustStore, load_identity_for_tls,
};

use super::super::passphrase_cache::IdentityPassphraseCache;

fn current_unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// Persistent TOFU trust store bridging [`TofuTrustStore`] to [`ConfigStore`].
#[derive(Clone, Debug)]
pub struct ConfigTofuStore {
    store: Arc<Mutex<ConfigStore>>,
}

impl ConfigTofuStore {
    /// Creates a persistent TOFU trust store backed by `store`.
    pub fn new(store: Arc<Mutex<ConfigStore>>) -> Self {
        Self { store }
    }
}

impl TofuTrustStore for ConfigTofuStore {
    fn lookup(
        &self,
        endpoint: &ServerEndpointKey,
        sha256_hex: &str,
    ) -> Result<TofuLookup, EmumbleError> {
        let guard = self.store.lock().unwrap_or_else(|e| e.into_inner());
        match guard.lookup_trusted_cert(endpoint, sha256_hex)? {
            CoreTofuLookup::Unknown => Ok(TofuLookup::Unknown),
            CoreTofuLookup::Matched(_) => Ok(TofuLookup::Matched),
            CoreTofuLookup::Mismatch { expected, .. } => Ok(TofuLookup::Mismatch {
                expected_sha256: expected.sha256_hex,
            }),
        }
    }

    fn trust_or_replace(
        &self,
        endpoint: &ServerEndpointKey,
        cert: &TrustedServerCertSummary,
    ) -> Result<(), EmumbleError> {
        let now_unix = current_unix_timestamp();
        let record = TrustedServerCert::from_summary(cert, now_unix)?;
        let mut guard = self.store.lock().unwrap_or_else(|e| e.into_inner());
        guard.replace_trusted_cert(endpoint.clone(), record)?;
        guard.save_trusted_certs()
    }
}

/// Resolves managed client TLS identities from [`ConfigStore`] for mutual TLS auth.
#[derive(Clone, Debug)]
pub struct ConfigClientIdentityProvider {
    store: Arc<Mutex<ConfigStore>>,
    passphrases: IdentityPassphraseCache,
}

impl ConfigClientIdentityProvider {
    /// Creates a client identity provider backed by `store`.
    pub fn new(store: Arc<Mutex<ConfigStore>>) -> Self {
        Self::with_passphrase_cache(store, IdentityPassphraseCache::default())
    }

    /// Creates a client identity provider backed by `store` and an in-memory `passphrases` cache.
    pub fn with_passphrase_cache(
        store: Arc<Mutex<ConfigStore>>,
        passphrases: IdentityPassphraseCache,
    ) -> Self {
        Self { store, passphrases }
    }
}

impl ClientIdentityProvider for ConfigClientIdentityProvider {
    fn resolve_identity(
        &self,
        identity_id: &IdentityId,
    ) -> Result<Option<LoadedClientIdentity>, EmumbleError> {
        let (format, bytes) = {
            let guard = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let Some(meta) = guard
                .identities()
                .iter()
                .find(|m| &m.id == identity_id)
                .cloned()
            else {
                return Ok(None);
            };
            let bytes = guard.read_identity_bytes(identity_id)?;
            (meta.format, bytes)
        };

        let cached_passphrase = self.passphrases.get(identity_id);
        let loaded = load_identity_for_tls(&bytes, format.into(), cached_passphrase.as_deref())
            .map_err(|err| EmumbleError::Protocol(err.to_string()))?;
        Ok(Some(loaded))
    }
}
