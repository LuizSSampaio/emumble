//! Construction helper for [`LiveServices`] wiring Mumble, audio, media, and VDO.ninja.

use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};

use emumble_audio::{AudioEngine, AudioHal};
use emumble_core::{ConfigStore, EmumbleError, UiWaker};
use emumble_media::{LiveMediaPipeline, MediaPipeline};
use emumble_mumble::{ClientIdentityProvider, LiveMumbleClient, LiveMumbleConfig, TofuTrustStore};
use emumble_vdo::{
    LiveVdoCoordinator, VdoCoordinator, VdoInboundAudioSink, VdoInboundVideoSink,
    VdoKeyframeRequestSink,
};
use tokio::sync::mpsc;

use super::LiveServices;
use crate::services::audio_init::build_live_audio;
use crate::services::passphrase_cache::IdentityPassphraseCache;
use crate::services::ptt::ShortcutHost;
use crate::services::sound_effects::SoundEffects;
use crate::services::vdo_audio::VdoAudioBridge;
use crate::services::vdo_lifecycle::{VdoChannelLifecycle, VdoChannelLifecycleArgs};
use crate::services::vdo_media_bridge::{VdoDecodedFrameStore, VdoMediaBridge};
use crate::updater::UpdateService;

pub(super) struct BuildInnerArgs {
    pub(super) config_store: Option<Arc<Mutex<ConfigStore>>>,
    pub(super) passphrases: IdentityPassphraseCache,
    pub(super) tofu_store: Arc<dyn TofuTrustStore>,
    pub(super) identity_provider: Arc<dyn ClientIdentityProvider>,
    pub(super) waker: Arc<dyn UiWaker>,
    pub(super) config: LiveMumbleConfig,
    pub(super) hal: Option<Arc<dyn AudioHal>>,
    pub(super) live_media: Option<Arc<LiveMediaPipeline>>,
    pub(super) shortcut_host: Arc<dyn ShortcutHost>,
}

pub(super) fn build_live_services(args: BuildInnerArgs) -> Result<LiveServices, EmumbleError> {
    let BuildInnerArgs {
        config_store,
        passphrases,
        tofu_store,
        identity_provider,
        waker,
        config,
        hal,
        live_media,
        shortcut_host,
    } = args;

    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let settings = config.audio_settings.clone();
    let sound_settings = config_store
        .as_ref()
        .map(|store| {
            store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .sound_settings()
                .clone()
        })
        .unwrap_or_default();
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
    let sound_effects = Arc::new(SoundEffects::new(sound_settings));
    live_audio.add_auxiliary_track(sound_effects.track());
    let audio_bridge = audio_bundle.bridge;
    let ptt = audio_bundle.ptt;
    let stream_open_error = audio_bundle.stream_open_error;
    let audio: Arc<dyn AudioEngine> = live_audio.clone();

    // Lazy live media pipeline: never opens display/loopback devices on construction,
    // and local loopback capture is never wired into `live_audio`'s speaker playback
    // (`AuxiliaryAudioTrack`) so local echo/feedback loops cannot occur.
    let live_media = live_media.unwrap_or_else(|| Arc::new(LiveMediaPipeline::new()));
    let media: Arc<dyn MediaPipeline> = live_media.clone();

    let live_vdo = Arc::new(LiveVdoCoordinator::with_waker(Arc::clone(&waker)));
    let vdo_frames = Arc::new(VdoDecodedFrameStore::new());
    let vdo_media = Arc::new(VdoMediaBridge::new(
        Arc::clone(&live_media),
        Arc::clone(&live_vdo),
        Arc::clone(&vdo_frames),
        event_tx.clone(),
        Arc::clone(&waker),
    ));
    let vdo_audio = Arc::new(VdoAudioBridge::new(
        Arc::clone(&live_audio),
        Arc::clone(&live_vdo),
    ));
    live_vdo.set_keyframe_sink(Some(
        Arc::clone(&vdo_media) as Arc<dyn VdoKeyframeRequestSink>
    ));
    live_vdo.set_video_sink(Some(Arc::clone(&vdo_media) as Arc<dyn VdoInboundVideoSink>));
    live_vdo.set_audio_sink(Some(Arc::clone(&vdo_audio) as Arc<dyn VdoInboundAudioSink>));

    let vdo_lifecycle = Arc::new(VdoChannelLifecycle::new(VdoChannelLifecycleArgs {
        mumble: Arc::clone(&mumble),
        live_vdo: Arc::clone(&live_vdo),
        live_media: Arc::clone(&live_media),
        vdo_media: Arc::clone(&vdo_media),
        vdo_audio: Arc::clone(&vdo_audio),
        config_store: config_store.clone(),
        event_tx: event_tx.clone(),
        waker: Arc::clone(&waker),
    }));
    let lc_weak = Arc::downgrade(&vdo_lifecycle);
    let end_tx = event_tx.clone();
    let end_waker = Arc::clone(&waker);
    vdo_media.set_capture_ended_cb(Some(Arc::new(move |reason| {
        if let Some(lc) = lc_weak.upgrade() {
            let _ = end_tx.send(emumble_core::AppEvent::Notification {
                level: emumble_core::NoticeLevel::Warning,
                message: format!("Screen share ended: {reason}"),
            });
            end_waker.wake();
            lc.invalidate_share_generation();
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    let _ = lc.stop_screen_share().await;
                });
            }
        }
    })));
    let vdo: Arc<dyn VdoCoordinator> = live_vdo.clone();

    Ok(LiveServices {
        mumble,
        config_store,
        passphrases,
        audio,
        live_audio,
        audio_bridge,
        ptt,
        media,
        live_media,
        vdo,
        live_vdo,
        vdo_frames,
        vdo_media,
        vdo_audio,
        vdo_lifecycle,
        sound_effects,
        updater: Arc::new(UpdateService::live()),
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
