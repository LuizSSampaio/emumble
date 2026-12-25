use std::sync::Arc;
use std::time::{Duration, Instant};

use emumble_core::events::VoiceTransportKind;
use emumble_mumble::voice::opus_codec::{OPUS_SAMPLE_RATE_HZ, SAMPLES_PER_20MS};
use emumble_mumble::voice::transport::{LiveVoicePipeline, VoicePipelineConfig};
use mumble_client_protocol::voice::VoiceEvent;
use mumble_client_protocol::{ConnectConfig, Event, Handle, connect};
use tokio::sync::mpsc;

use super::mock_server::MockVoiceServer;

pub fn tone_pcm() -> Vec<f32> {
    (0..SAMPLES_PER_20MS)
        .map(|i| {
            (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / OPUS_SAMPLE_RATE_HZ as f32).sin()
                * 0.25
        })
        .collect()
}

pub async fn connect_pipeline(
    server: &MockVoiceServer,
) -> (
    Handle,
    Arc<LiveVoicePipeline>,
    mpsc::UnboundedReceiver<VoiceEvent>,
    tokio::task::JoinHandle<()>,
) {
    let conn = connect(ConnectConfig {
        host: "127.0.0.1".to_owned(),
        port: server.tcp_port,
        username: "tester".to_owned(),
        password: None,
        tokens: Vec::new(),
        identity: None,
        verify_cert: Arc::new(|_| true),
        login_timeout: Duration::from_secs(5),
    })
    .await
    .expect("connect");

    let pipeline = Arc::new(
        LiveVoicePipeline::new(VoicePipelineConfig {
            jitter_target_ms: 20,
            ..VoicePipelineConfig::default()
        })
        .expect("pipeline"),
    );
    let voice_rx = pipeline
        .start_transport(conn.handle.clone(), server.udp_addr)
        .await
        .expect("start voice");
    let mut events = conn.events;
    let p = Arc::clone(&pipeline);
    let fwd = tokio::spawn(async move {
        while let Some(ev) = events.recv().await {
            match ev {
                Event::CryptSetup(setup) => p.on_crypt_setup(setup),
                Event::UdpTunnel(pkt) => p.on_tunnel(pkt),
                Event::Disconnected(_) => break,
                _ => {}
            }
        }
    });
    (conn.handle, pipeline, voice_rx, fwd)
}

pub async fn wait_for_transport(
    voice_rx: &mut mpsc::UnboundedReceiver<VoiceEvent>,
    pipeline: &LiveVoicePipeline,
    expected: VoiceTransportKind,
    timeout: Duration,
) {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(!remain.is_zero(), "timed out waiting for {expected:?}");
        let ev = tokio::time::timeout(remain, voice_rx.recv())
            .await
            .expect("timeout")
            .expect("voice channel closed");
        if let Some(kind) = pipeline.ingest_voice_event(ev, Instant::now()).unwrap()
            && kind == expected
        {
            return;
        }
    }
}
