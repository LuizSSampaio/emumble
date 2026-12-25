//! Phase 2 live Mumble service wiring backed by [`ConfigStore`] or in-memory stores.

use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use emumble_audio::{AudioEngine, StubAudioEngine};
use emumble_core::config::{TofuLookup as CoreTofuLookup, TrustedServerCert};
use emumble_core::{
    AppEvent, ConfigStore, EmumbleError, IdentityId, ServerEndpointKey, TrustedServerCertSummary,
    UiWaker,
};
use emumble_media::{MediaPipeline, StubMediaPipeline};
use emumble_mumble::{
    ClientIdentityProvider, InMemoryTofuStore, LiveMumbleClient, LiveMumbleConfig,
    LoadedClientIdentity, MumbleClient, NoopClientIdentityProvider, TofuLookup, TofuTrustStore,
    load_identity_for_tls,
};
use emumble_vdo::{StubVdoCoordinator, VdoCoordinator};
use tokio::sync::mpsc;

use super::passphrase_cache::IdentityPassphraseCache;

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

/// Holds the live Phase 2 [`LiveMumbleClient`], optional [`ConfigStore`], and Phase 1
/// audio/media/vdo stub services.
#[derive(Clone)]
pub struct LiveServices {
    pub mumble: Arc<LiveMumbleClient>,
    pub config_store: Option<Arc<Mutex<ConfigStore>>>,
    pub passphrases: IdentityPassphraseCache,
    pub audio: Arc<dyn AudioEngine>,
    pub media: Arc<dyn MediaPipeline>,
    pub vdo: Arc<dyn VdoCoordinator>,
    event_rx: Arc<Mutex<Option<mpsc::UnboundedReceiver<AppEvent>>>>,
}

impl LiveServices {
    /// Constructs live services wired to a persistent [`ConfigStore`] for TOFU pins,
    /// managed client identities, bookmarks, and settings.
    pub fn from_config_store(
        config_store: Arc<Mutex<ConfigStore>>,
        waker: Arc<dyn UiWaker>,
        config: LiveMumbleConfig,
    ) -> Result<Self, EmumbleError> {
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let passphrases = IdentityPassphraseCache::default();
        let tofu_store: Arc<dyn TofuTrustStore> =
            Arc::new(ConfigTofuStore::new(Arc::clone(&config_store)));
        let identity_provider: Arc<dyn ClientIdentityProvider> =
            Arc::new(ConfigClientIdentityProvider::with_passphrase_cache(
                Arc::clone(&config_store),
                passphrases.clone(),
            ));
        let mumble = Arc::new(
            LiveMumbleClient::new(
                tofu_store,
                identity_provider,
                event_tx,
                Arc::clone(&waker),
                config,
            )
            .map_err(|err| EmumbleError::Protocol(err.to_string()))?,
        );
        Ok(Self {
            mumble,
            config_store: Some(config_store),
            passphrases,
            audio: Arc::new(StubAudioEngine::new()),
            media: Arc::new(StubMediaPipeline::new()),
            vdo: Arc::new(StubVdoCoordinator::with_waker(waker)),
            event_rx: Arc::new(Mutex::new(Some(event_rx))),
        })
    }

    /// Constructs headless/ephemeral live services using [`InMemoryTofuStore`] and
    /// [`NoopClientIdentityProvider`] with no disk persistence.
    pub fn in_memory(
        waker: Arc<dyn UiWaker>,
        config: LiveMumbleConfig,
    ) -> Result<Self, EmumbleError> {
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let mumble = Arc::new(
            LiveMumbleClient::new(
                Arc::new(InMemoryTofuStore::new()),
                Arc::new(NoopClientIdentityProvider),
                event_tx,
                Arc::clone(&waker),
                config,
            )
            .map_err(|err| EmumbleError::Protocol(err.to_string()))?,
        );
        Ok(Self {
            mumble,
            config_store: None,
            passphrases: IdentityPassphraseCache::default(),
            audio: Arc::new(StubAudioEngine::new()),
            media: Arc::new(StubMediaPipeline::new()),
            vdo: Arc::new(StubVdoCoordinator::with_waker(waker)),
            event_rx: Arc::new(Mutex::new(Some(event_rx))),
        })
    }

    /// Takes the unbounded [`AppEvent`] receiver once so [`crate::bridge::LiveBackendHandler`]
    /// can forward client events to the bounded UI [`crate::bridge::EventEmitter`].
    pub fn take_event_rx(&self) -> Option<mpsc::UnboundedReceiver<AppEvent>> {
        self.event_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    /// Logs a concise, secret-free summary of the initialized live services.
    pub fn log_summary(&self) {
        tracing::info!(
            mumble_phase = ?self.mumble.phase(),
            has_config_store = self.config_store.is_some(),
            audio_state = ?self.audio.engine_state(),
            media_state = ?self.media.pipeline_state(),
            vdo_signaling_state = ?self.vdo.signaling_state(),
            "initialized Phase 2 live Mumble services"
        );
    }
}

impl fmt::Debug for LiveServices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveServices")
            .field("mumble_phase", &self.mumble.phase())
            .field("has_config_store", &self.config_store.is_some())
            .field("passphrases", &self.passphrases)
            .field("audio_state", &self.audio.engine_state())
            .field("media_state", &self.media.pipeline_state())
            .field("vdo_signaling_state", &self.vdo.signaling_state())
            .finish()
    }
}
