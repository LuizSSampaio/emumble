use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use emumble_core::config::IdentityMaterial;
use emumble_core::events::{BackendCommand, ConnectionPhase, NoopUiWaker};
use emumble_core::ids::ServerEndpointKey;
use emumble_mumble::identity::{ClientKeyAlgorithm, generate_self_signed_identity};
use emumble_mumble::tls::tofu::InMemoryTofuStore;
use emumble_mumble::voice::failover::effective_opus_bitrate_bps;
use emumble_mumble::voice::jitter::{JitterBufferPool, JitterConfig, SpeakerPcmFrame};
use emumble_mumble::voice::opus_codec::{OpusVoiceChannels, OpusVoiceEncoder};
use emumble_mumble::voice::transport::{LiveVoicePipeline, VoicePipelineConfig};
use emumble_mumble::{
    LiveMumbleClient, LiveMumbleConfig, MumbleClient, MumbleConnectRequest,
    NoopClientIdentityProvider,
};
use mumble_client_protocol::voice::{Transport, VoicePacket};
use tokio::sync::mpsc;

fn encode_tone(enc: &mut OpusVoiceEncoder) -> Bytes {
    let pcm = vec![0.1f32; enc.frame_samples()];
    let mut out = Vec::new();
    enc.encode_frame(&pcm, &mut out).unwrap();
    Bytes::from(out)
}

fn pkt(seq: u64, payload: Bytes, is_last: bool) -> VoicePacket {
    VoicePacket {
        session: 1,
        seq,
        payload,
        is_last,
        via_listener: false,
        whisper: None,
        positional: None,
        transport: Transport::Udp,
    }
}

#[test]
fn jitter_buffer_overflow_out_of_order_insertion_preserves_order() {
    let t0 = Instant::now();
    let mut enc = OpusVoiceEncoder::new(20, 40_000, true, None).unwrap();
    let payload = encode_tone(&mut enc);
    let mut pool = JitterBufferPool::new(
        OpusVoiceChannels::Mono,
        JitterConfig {
            target_latency_ms: 20,
            ..JitterConfig::default()
        },
    );

    // Fill all 64 queue slots with seq 0, then seqs 4, 6, ..., 128 (leaving a hole at seq 2)
    pool.push(pkt(0, payload.clone(), false), t0).unwrap();
    for i in 2..65u64 {
        pool.push(pkt(i * 2, payload.clone(), false), t0).unwrap();
    }
    assert_eq!(pool.speaker(1).unwrap().queued_packets(), 64);

    // Now seq 2 arrives out-of-order when queue is full: seq 0 is dropped, seq 2 must become front!
    pool.push(pkt(2, payload, false), t0).unwrap();
    assert_eq!(pool.speaker(1).unwrap().queued_packets(), 64);

    let mut out: Vec<SpeakerPcmFrame> = Vec::new();
    let _ = pool.pull(&mut out, t0);
    assert_eq!(out.len(), 1);
    assert!(
        !out[0].is_plc,
        "seq 2 was inserted in the queue and must NOT trigger PLC or be discarded as late"
    );
    assert_eq!(pool.speaker(1).unwrap().late_discarded(), 0);
}

#[test]
fn jitter_huge_forward_gap_resyncs_when_empty_and_effective_bitrate_extremes() {
    let t0 = Instant::now();
    let mut enc = OpusVoiceEncoder::new(20, 40_000, true, None).unwrap();
    let payload = encode_tone(&mut enc);
    let mut pool = JitterBufferPool::new(
        OpusVoiceChannels::Mono,
        JitterConfig {
            target_latency_ms: 20,
            ..JitterConfig::default()
        },
    );

    pool.push(pkt(10, payload.clone(), false), t0).unwrap();
    let mut out = Vec::new();
    let _ = pool.pull(&mut out, t0);
    assert_eq!(out.len(), 1);
    // Huge forward gap > MAX_FUTURE_SEQ_DELTA (5000) with empty queue must resync
    pool.push(pkt(20_000, payload, false), t0 + Duration::from_millis(20))
        .unwrap();
    out.clear();
    let _ = pool.pull(&mut out, t0 + Duration::from_millis(20));
    assert_eq!(out.len(), 1);
    assert!(!out[0].is_plc);

    // Extreme bitrate bounds
    assert_eq!(effective_opus_bitrate_bps(0, Some(0), 10), 6_000);
    assert_eq!(effective_opus_bitrate_bps(1, Some(1), 20), 6_000);
    assert_eq!(effective_opus_bitrate_bps(u32::MAX, None, 20), 192_000);
    assert_eq!(
        effective_opus_bitrate_bps(u32::MAX, Some(u32::MAX), 10),
        192_000
    );
    assert_eq!(effective_opus_bitrate_bps(64_000, Some(50_000), 0), 6_000);
}

#[test]
fn self_deaf_and_secret_debug_redaction_checks() {
    let pipeline = LiveVoicePipeline::new(VoicePipelineConfig::default()).unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    pipeline.set_outgoing_tap(Some(tx));
    pipeline.set_self_deaf(true);
    pipeline.set_self_mute(false);
    // Unmuting while still self_deaf must STILL suppress TX
    pipeline.push_capture_pcm(&vec![0.1; 960], true).unwrap();
    assert!(rx.try_recv().is_err());

    // Redaction checks across DTOs
    let secret = "TopSecretValue98765";
    let req = MumbleConnectRequest::new(ServerEndpointKey::new("127.0.0.1", 64738).unwrap(), "bob")
        .with_password(secret)
        .with_access_tokens(vec![secret.to_owned()]);
    assert!(!format!("{req:?}").contains(secret));

    let cmd = BackendCommand::Connect {
        bookmark_id: None,
        endpoint: ServerEndpointKey::new("127.0.0.1", 64738).unwrap(),
        username: "bob".to_owned(),
        password: Some(secret.to_owned()),
        identity_id: None,
    };
    assert!(!format!("{cmd:?}").contains(secret));

    let tok_cmd = BackendCommand::SetAccessTokens {
        tokens: vec![secret.to_owned()],
    };
    assert!(!format!("{tok_cmd:?}").contains(secret));

    let mat =
        IdentityMaterial::new(b"PRIVATE_RAW_KEY_BYTES".to_vec(), Some(secret.to_owned())).unwrap();
    let mat_dbg = format!("{mat:?}");
    assert!(!mat_dbg.contains(secret));
    assert!(!mat_dbg.contains("PRIVATE_RAW_KEY_BYTES"));

    let generated =
        generate_self_signed_identity("bob", ClientKeyAlgorithm::EcdsaP256, Some(secret)).unwrap();
    let gen_dbg = format!("{generated:?}");
    assert!(!gen_dbg.contains("BEGIN PRIVATE KEY"));
    assert!(!gen_dbg.contains(secret));
}

#[tokio::test]
async fn rapid_connect_disconnect_reconnect_does_not_hang_or_leave_stale_state() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let ep = ServerEndpointKey::new("127.0.0.1", port).unwrap();
    let _accept_drain = tokio::spawn(async move {
        while let Ok((_sock, _)) = listener.accept().await {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });

    let (tx, _rx) = mpsc::unbounded_channel();
    let client = Arc::new(
        LiveMumbleClient::new(
            Arc::new(InMemoryTofuStore::new()),
            Arc::new(NoopClientIdentityProvider),
            tx,
            Arc::new(NoopUiWaker),
            LiveMumbleConfig {
                connect_timeout: Duration::from_millis(250),
                ..LiveMumbleConfig::default()
            },
        )
        .unwrap(),
    );

    let mut tasks = Vec::new();
    for i in 0..8 {
        let c = Arc::clone(&client);
        let e = ep.clone();
        tasks.push(tokio::spawn(async move {
            let _ = c
                .connect(MumbleConnectRequest::new(e, format!("u{i}")))
                .await;
        }));
        if i % 2 == 0 {
            let c2 = Arc::clone(&client);
            tasks.push(tokio::spawn(async move {
                let _ = c2.disconnect().await;
            }));
        }
    }
    for t in tasks {
        t.await.unwrap();
    }
    client.disconnect().await.unwrap();
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
}
