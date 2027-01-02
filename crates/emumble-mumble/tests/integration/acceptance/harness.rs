//! Shared test harness client builders and PCM helpers for `acceptance_phase2`.

use std::sync::Arc;
use std::time::Duration;

use emumble_core::config::audio::AudioSettings;
use emumble_core::events::{AppEvent, NoopUiWaker};
use emumble_mumble::voice::{OPUS_SAMPLE_RATE_HZ, SAMPLES_PER_20MS};
use emumble_mumble::{
    ClientIdentityProvider, InMemoryTofuStore, LiveMumbleClient, LiveMumbleConfig,
};
use tokio::sync::mpsc;

pub fn make_client(
    store: Arc<InMemoryTofuStore>,
    identity_provider: Arc<dyn ClientIdentityProvider>,
) -> (LiveMumbleClient, mpsc::UnboundedReceiver<AppEvent>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let client = LiveMumbleClient::new(
        store,
        identity_provider,
        tx,
        Arc::new(NoopUiWaker),
        LiveMumbleConfig {
            connect_timeout: Duration::from_secs(4),
            ping_timeout: Duration::from_secs(1),
            metrics_interval: Duration::from_millis(80),
            reconnect_backoff: vec![Duration::from_millis(25)],
            audio_settings: AudioSettings::default(),
            jitter_target_ms: 20,
        },
    )
    .expect("LiveMumbleClient");
    (client, rx)
}

pub fn tone_pcm() -> Vec<f32> {
    (0..SAMPLES_PER_20MS)
        .map(|i| {
            (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / OPUS_SAMPLE_RATE_HZ as f32).sin()
                * 0.25
        })
        .collect()
}
