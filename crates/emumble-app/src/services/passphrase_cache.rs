//! In-memory passphrase cache for unlocked or newly created/imported client identities.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use emumble_core::IdentityId;

/// Thread-safe, in-memory-only cache mapping [`IdentityId`] to its decryption passphrase.
///
/// Passphrases are never persisted to disk and are redacted in [`fmt::Debug`].
#[derive(Clone, Default)]
pub struct IdentityPassphraseCache {
    inner: Arc<Mutex<HashMap<IdentityId, String>>>,
}

impl IdentityPassphraseCache {
    /// Stores `passphrase` for `id` in memory.
    pub fn insert(&self, id: IdentityId, passphrase: String) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(id, passphrase);
    }

    /// Returns the cached passphrase for `id`, if unlocked in this session.
    pub fn get(&self, id: &IdentityId) -> Option<String> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.get(id).cloned()
    }

    /// Removes any cached passphrase for `id`.
    pub fn remove(&self, id: &IdentityId) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(id);
    }
}

impl fmt::Debug for IdentityPassphraseCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.inner.lock().unwrap_or_else(|e| e.into_inner()).len();
        f.debug_struct("IdentityPassphraseCache")
            .field("unlocked_count", &count)
            .field("passphrases", &"[REDACTED]")
            .finish()
    }
}
