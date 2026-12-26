//! Phase 2/3 live Mumble + Audio service wiring backed by [`ConfigStore`] or in-memory stores.

mod lifecycle;
mod stores;

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};

use emumble_audio::{AudioEngine, AudioHal, LiveAudioEngine};
use emumble_core::config::AudioSettings;
use emumble_core::{AppEvent, ConfigStore, EmumbleError, UiWaker};
use emumble_media::{LiveMediaPipeline, MediaPipeline};
use emumble_mumble::{
    ClientIdentityProvider, InMemoryTofuStore, LiveMumbleClient, LiveMumbleConfig, MumbleClient,
    NoopClientIdentityProvider, TofuTrustStore,
};
use emumble_vdo::{StubVdoCoordinator, VdoCoordinator};
use tokio::sync::mpsc;

pub use stores::{ConfigClientIdentityProvider, ConfigTofuStore};

use super::audio_bridge::MumbleAudioBridge;
use super::audio_init::build_live_audio;
use super::passphrase_cache::IdentityPassphraseCache;
use super::ptt::{NoopShortcutHost, PttController, ShortcutHost};

/// Holds live Mumble, audio engine, PTT controller, optional [`ConfigStore`], and media/vdo stubs.
#[derive(Clone)]
pub struct LiveServices {
    pub mumble: Arc<LiveMumbleClient>,
    pub config_store: Option<Arc<Mutex<ConfigStore>>>,
    pub passphrases: IdentityPassphraseCache,
    pub audio: Arc<dyn AudioEngine>,
    pub live_audio: Arc<LiveAudioEngine>,
    pub audio_bridge: Arc<MumbleAudioBridge>,
    pub ptt: Arc<PttController>,
    pub media: Arc<dyn MediaPipeline>,
    pub live_media: Arc<LiveMediaPipeline>,
    pub vdo: Arc<dyn VdoCoordinator>,
    audio_settings: Arc<Mutex<AudioSettings>>,
    preview_active: Arc<AtomicBool>,
    stream_sync_lock: Arc<Mutex<()>>,
    stream_open_error: Arc<Mutex<Option<String>>>,
    lifecycle_gen: Arc<AtomicU64>,
    pending_connect: Arc<AtomicBool>,
    event_tx: mpsc::UnboundedSender<AppEvent>,
    event_rx: Arc<Mutex<Option<mpsc::UnboundedReceiver<AppEvent>>>>,
}

impl LiveServices {
    /// Constructs live services wired to a persistent [`ConfigStore`].
    pub fn from_config_store(
        config_store: Arc<Mutex<ConfigStore>>,
        waker: Arc<dyn UiWaker>,
        config: LiveMumbleConfig,
    ) -> Result<Self, EmumbleError> {
        Self::from_config_store_with_audio(
            config_store,
            waker,
            config,
            None,
            Arc::new(NoopShortcutHost),
        )
    }

    /// Constructs persistent live services with injectable audio HAL and shortcut host seams.
    pub fn from_config_store_with_audio(
        config_store: Arc<Mutex<ConfigStore>>,
        waker: Arc<dyn UiWaker>,
        mut config: LiveMumbleConfig,
        hal: Option<Arc<dyn AudioHal>>,
        shortcut_host: Arc<dyn ShortcutHost>,
    ) -> Result<Self, EmumbleError> {
        let settings = {
            let guard = config_store.lock().unwrap_or_else(|e| e.into_inner());
            guard.audio_settings().clone()
        };
        if config.audio_settings == AudioSettings::default() {
            config.audio_settings = settings;
        }
        let passphrases = IdentityPassphraseCache::default();
        let tofu_store: Arc<dyn TofuTrustStore> =
            Arc::new(ConfigTofuStore::new(Arc::clone(&config_store)));
        let identity_provider: Arc<dyn ClientIdentityProvider> =
            Arc::new(ConfigClientIdentityProvider::with_passphrase_cache(
                Arc::clone(&config_store),
                passphrases.clone(),
            ));
        Self::build_inner(
            Some(config_store),
            passphrases,
            tofu_store,
            identity_provider,
            waker,
            config,
            hal,
            shortcut_host,
        )
    }

    /// Constructs headless/ephemeral live services with no disk persistence.
    pub fn in_memory(
        waker: Arc<dyn UiWaker>,
        config: LiveMumbleConfig,
    ) -> Result<Self, EmumbleError> {
        Self::in_memory_with_audio(waker, config, None, Arc::new(NoopShortcutHost))
    }

    /// Constructs ephemeral live services with injectable audio HAL and shortcut host seams.
    pub fn in_memory_with_audio(
        waker: Arc<dyn UiWaker>,
        config: LiveMumbleConfig,
        hal: Option<Arc<dyn AudioHal>>,
        shortcut_host: Arc<dyn ShortcutHost>,
    ) -> Result<Self, EmumbleError> {
        Self::build_inner(
            None,
            IdentityPassphraseCache::default(),
            Arc::new(InMemoryTofuStore::new()),
            Arc::new(NoopClientIdentityProvider),
            waker,
            config,
            hal,
            shortcut_host,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build_inner(
        config_store: Option<Arc<Mutex<ConfigStore>>>,
        passphrases: IdentityPassphraseCache,
        tofu_store: Arc<dyn TofuTrustStore>,
        identity_provider: Arc<dyn ClientIdentityProvider>,
        waker: Arc<dyn UiWaker>,
        config: LiveMumbleConfig,
        hal: Option<Arc<dyn AudioHal>>,
        shortcut_host: Arc<dyn ShortcutHost>,
    ) -> Result<Self, EmumbleError> {
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let settings = config.audio_settings.clone();
        let mumble = Arc::new(
            LiveMumbleClient::new(
                tofu_store,
                identity_provider,
                event_tx.clone(),
                Arc::clone(&waker),
                config,
            )
            .map_err(|err| EmumbleError::Protocol(err.to_string()))?,
        );
        let audio_bundle = build_live_audio(
            Arc::clone(&mumble),
            config_store.clone(),
            event_tx.clone(),
            Arc::clone(&waker),
            &settings,
            hal,
            shortcut_host,
        )?;
        let live_audio = audio_bundle.engine;
        let audio_bridge = audio_bundle.bridge;
        let ptt = audio_bundle.ptt;
        let stream_open_error = audio_bundle.stream_open_error;
        let audio: Arc<dyn AudioEngine> = live_audio.clone();
        // Lazy live media pipeline: never opens display/loopback devices on construction,
        // and local loopback capture is never wired into `live_audio`'s speaker playback
        // (`AuxiliaryAudioTrack`) so local echo/feedback loops cannot occur.
        let live_media = Arc::new(LiveMediaPipeline::new());
        let media: Arc<dyn MediaPipeline> = live_media.clone();

        Ok(Self {
            mumble,
            config_store,
            passphrases,
            audio,
            live_audio,
            audio_bridge,
            ptt,
            media,
            live_media,
            vdo: Arc::new(StubVdoCoordinator::with_waker(waker)),
            audio_settings: Arc::new(Mutex::new(settings)),
            preview_active: Arc::new(AtomicBool::new(false)),
            stream_sync_lock: Arc::new(Mutex::new(())),
            stream_open_error,
            lifecycle_gen: Arc::new(AtomicU64::new(0)),
            pending_connect: Arc::new(AtomicBool::new(false)),
            event_tx,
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
            "initialized live Mumble + Audio services"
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
            .field("preview_active", &self.is_preview_active())
            .field("media_state", &self.media.pipeline_state())
            .field("vdo_signaling_state", &self.vdo.signaling_state())
            .finish()
    }
}
