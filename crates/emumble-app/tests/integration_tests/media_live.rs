use std::sync::{Arc, Mutex};

use emumble_app::services::{LiveServices, NoopShortcutHost, Phase1Services, init_tls_provider};
use emumble_audio::{AudioEngineState, MockAudioHal};
use emumble_core::{ConfigStore, EmumbleError, NoopUiWaker};
use emumble_media::{MediaPipelineState, SystemAudioCapture, current_platform_media_info};
use emumble_mumble::LiveMumbleConfig;

use crate::helpers::{CountingWaker, TempDirGuard, isolated_paths};

#[test]
fn live_services_constructs_lazy_live_media_pipeline_in_headless_env() {
    let _ = init_tls_provider();
    let waker = Arc::new(CountingWaker::default());

    let services = LiveServices::in_memory_with_audio(
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(Arc::new(MockAudioHal::empty())),
        Arc::new(NoopShortcutHost),
    )
    .expect("in-memory LiveServices must succeed in headless environments");

    // LiveMediaPipeline::new() must be 100% lazy on startup.
    assert_eq!(services.audio.engine_state(), AudioEngineState::Stopped);
    assert_eq!(services.media.pipeline_state(), MediaPipelineState::Idle);
    assert!(!services.media.loopback_status().active);
    assert_eq!(
        services.media.platform_info(),
        current_platform_media_info()
    );
    assert!(services.live_media.active_encoder_config().is_none());
    assert!(
        services.media.subscribe_frames().is_some(),
        "LiveServices must expose LiveMediaPipeline rather than StubMediaPipeline"
    );

    // SystemAudioCapture is implemented on live_media without wiring it into speaker playback.
    let sys_audio: Arc<dyn SystemAudioCapture> = services.live_media.clone();
    assert!(!sys_audio.loopback_status().active);
    assert!(!services.live_audio.remove_auxiliary_track("loopback"));
    assert!(!services.live_audio.remove_auxiliary_track("system-audio"));

    // Persistent config-store construction also succeeds lazily.
    let temp = TempDirGuard::new("emumble-live-media-store");
    let store = Arc::new(Mutex::new(
        ConfigStore::open(isolated_paths(temp.path())).expect("open config store"),
    ));
    let stored_services = LiveServices::from_config_store_with_audio(
        store,
        waker,
        LiveMumbleConfig::default(),
        Some(Arc::new(MockAudioHal::empty())),
        Arc::new(NoopShortcutHost),
    )
    .expect("persistent LiveServices must construct lazily");
    assert_eq!(
        stored_services.media.pipeline_state(),
        MediaPipelineState::Idle
    );
    assert!(stored_services.media.subscribe_frames().is_some());
}

#[test]
fn phase1_services_remains_on_stub_media_pipeline() {
    let phase1 = Phase1Services::with_waker(Arc::new(NoopUiWaker));
    assert_eq!(phase1.media.pipeline_state(), MediaPipelineState::Idle);
    assert!(phase1.media.list_sources().unwrap().is_empty());
    assert!(phase1.media.subscribe_frames().is_none());
    let err = phase1.media.start_capture("display-0").unwrap_err();
    assert!(matches!(err, EmumbleError::Media(ref msg) if msg.contains("not yet implemented")));
}
