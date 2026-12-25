use std::sync::Arc;

use emumble_core::error::EmumbleError;
use emumble_core::events::ConnectionPhase;
use rustls::crypto::CryptoProvider;

// ---------------------------------------------------------------------------
// Domain Service Stub & TLS Crypto Provider Adapters
// ---------------------------------------------------------------------------

pub fn mumble_aws_lc_rs_provider() -> CryptoProvider {
    emumble_mumble::default_crypto_provider()
}

pub fn install_mumble_tls_provider_idempotent() -> Result<(), EmumbleError> {
    emumble_mumble::install_crypto_provider()
}

pub fn exercise_mumble_stub() -> Result<(), EmumbleError> {
    use emumble_mumble::{MumbleClient, StubMumbleClient};
    let client = StubMumbleClient::new();
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| EmumbleError::Protocol(err.to_string()))?;
    rt.block_on(client.disconnect())
}

pub fn exercise_audio_stub() -> Result<(), EmumbleError> {
    use emumble_audio::{AudioDirection, AudioEngine, StubAudioEngine};
    let engine = StubAudioEngine::new();
    let _ = engine.list_devices(AudioDirection::Input)?;
    let _ = engine.meter_snapshot();
    engine.set_self_muted(true)
}

pub fn exercise_media_stub() -> Result<(), EmumbleError> {
    use emumble_media::{ScreenCaptureProvider, StubMediaPipeline};
    let pipeline = StubMediaPipeline::new();
    let _ = pipeline.list_sources()?;
    pipeline.start_capture("display-0")
}

pub fn exercise_vdo_stub() -> Result<(), EmumbleError> {
    use emumble_vdo::{StubVdoCoordinator, VdoCoordinator};
    let coord = StubVdoCoordinator::new();
    assert!(coord.metrics("stream-1").is_none());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| EmumbleError::Vdo(err.to_string()))?;
    rt.block_on(coord.stop_publish("stream-1".to_string()))
}

pub fn exercise_all_domain_stubs_concurrent(threads: usize) -> Vec<Result<(), EmumbleError>> {
    use emumble_audio::{AudioEngine, StubAudioEngine};
    use emumble_media::{LoopbackCaptureProvider, ScreenCaptureProvider, StubMediaPipeline};
    use emumble_mumble::{MumbleClient, StubMumbleClient};
    use emumble_vdo::{StubVdoCoordinator, VdoCoordinator};

    fn assert_send_sync<T: Send + Sync + ?Sized>() {}
    assert_send_sync::<StubMumbleClient>();
    assert_send_sync::<StubAudioEngine>();
    assert_send_sync::<StubMediaPipeline>();
    assert_send_sync::<StubVdoCoordinator>();
    assert_send_sync::<dyn MumbleClient>();
    assert_send_sync::<dyn AudioEngine>();
    assert_send_sync::<dyn ScreenCaptureProvider>();
    assert_send_sync::<dyn LoopbackCaptureProvider>();
    assert_send_sync::<dyn VdoCoordinator>();

    let mumble = Arc::new(StubMumbleClient::new());
    let audio = Arc::new(StubAudioEngine::new());
    let media = Arc::new(StubMediaPipeline::new());
    let vdo = Arc::new(StubVdoCoordinator::new());

    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(threads);
        for _ in 0..threads {
            let m = Arc::clone(&mumble);
            let a = Arc::clone(&audio);
            let md = Arc::clone(&media);
            let v = Arc::clone(&vdo);
            handles.push(scope.spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("build thread-local tokio runtime");
                let r_m = rt.block_on(m.disconnect());
                let r_a = a.set_self_muted(true);
                let r_md = md.start_capture("display-0");
                let r_v = rt.block_on(v.stop_publish("stream-1".to_string()));
                vec![r_m, r_a, r_md, r_v]
            }));
        }
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("domain worker thread panicked"))
            .collect()
    })
}
