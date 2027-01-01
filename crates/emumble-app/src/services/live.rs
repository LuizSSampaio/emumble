//! Live Mumble, Audio, Media, and VDO.ninja service wiring backed by [`ConfigStore`] or memory.

mod builder;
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
use emumble_vdo::{LiveVdoCoordinator, VdoCoordinator};
use tokio::sync::mpsc;

pub use stores::{ConfigClientIdentityProvider, ConfigTofuStore};

use self::builder::{BuildInnerArgs, build_live_services};
use super::audio_bridge::MumbleAudioBridge;
use super::passphrase_cache::IdentityPassphraseCache;
use super::ptt::{NoopShortcutHost, PttController, ShortcutHost};
use super::sound_effects::SoundEffects;
use super::vdo_audio::VdoAudioBridge;
use super::vdo_lifecycle::VdoChannelLifecycle;
use super::vdo_media_bridge::{VdoDecodedFrameStore, VdoMediaBridge};
use crate::updater::UpdateService;

/// Holds live Mumble, audio, media, VDO.ninja, PTT, and optional [`ConfigStore`] services.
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
    pub live_vdo: Arc<LiveVdoCoordinator>,
    pub vdo_frames: Arc<VdoDecodedFrameStore>,
    pub vdo_media: Arc<VdoMediaBridge>,
    pub vdo_audio: Arc<VdoAudioBridge>,
    pub vdo_lifecycle: Arc<VdoChannelLifecycle>,
    pub sound_effects: Arc<SoundEffects>,
    pub updater: Arc<UpdateService>,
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
        build_live_services(BuildInnerArgs {
            config_store: Some(config_store),
            passphrases,
            tofu_store,
            identity_provider,
            waker,
            config,
            hal,
            live_media: None,
            shortcut_host,
        })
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
        Self::in_memory_with_media_and_audio(waker, config, None, hal, shortcut_host)
    }

    /// Constructs ephemeral live services with injectable media pipeline, audio HAL, and shortcut host seams.
    pub fn in_memory_with_media_and_audio(
        waker: Arc<dyn UiWaker>,
        config: LiveMumbleConfig,
        live_media: Option<Arc<LiveMediaPipeline>>,
        hal: Option<Arc<dyn AudioHal>>,
        shortcut_host: Arc<dyn ShortcutHost>,
    ) -> Result<Self, EmumbleError> {
        build_live_services(BuildInnerArgs {
            config_store: None,
            passphrases: IdentityPassphraseCache::default(),
            tofu_store: Arc::new(InMemoryTofuStore::new()),
            identity_provider: Arc::new(NoopClientIdentityProvider),
            waker,
            config,
            hal,
            live_media,
            shortcut_host,
        })
    }

    /// Replaces the default updater service (used by integration tests with mock transports).
    pub fn with_updater(mut self, updater: Arc<UpdateService>) -> Self {
        self.updater = updater;
        self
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
            "initialized live Mumble + Audio + Media + VDO services"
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
            .field("current_version", &self.updater.current_version())
            .finish()
    }
}
