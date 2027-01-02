//! Unit tests for voice failover metrics, Opus codec, packetizer, and live pipeline.

mod jitter;

use std::time::{Duration, Instant};

use bytes::Bytes;
use emumble_core::config::audio::AudioSettings;
use emumble_core::error::EmumbleError;
use emumble_core::events::VoiceTransportKind;
use mumble_client_protocol::voice::{
    CryptStats, LinkStats, OutgoingAudio, Transport, VOICE_TARGET_MAX, VoicePacket,
};
use tokio::sync::mpsc;

use super::{
    LiveVoicePipeline, OPUS_SAMPLE_RATE_HZ, OpusVoiceChannels, OpusVoiceDecoder, OpusVoiceEncoder,
    OutboundPacketizer, SAMPLES_PER_10MS, SAMPLES_PER_20MS, SpeakerPcmFrame, VoiceError,
    VoicePipelineConfig, effective_opus_bitrate_bps, link_stats_to_metrics, link_stats_to_udp_ping,
    transport_to_kind,
};

fn sine_frame(samples: usize, freq_hz: f32) -> Vec<f32> {
    (0..samples)
        .map(|i| {
            (2.0 * std::f32::consts::PI * freq_hz * (i as f32) / OPUS_SAMPLE_RATE_HZ as f32).sin()
                * 0.25
        })
        .collect()
}

#[test]
fn voice_error_converts_into_protocol_error() {
    let err = VoiceError::Packetizer("bad target".to_owned());
    let core_err: EmumbleError = err.into();
    assert!(matches!(core_err, EmumbleError::Protocol(msg) if msg.contains("bad target")));
}

#[test]
fn effective_bitrate_subtracts_framing_overhead_and_clamps() {
    // 20 ms => 50 pkt/s * 72 B * 8 = 28_800 bps overhead
    assert_eq!(effective_opus_bitrate_bps(64_000, Some(72_000), 20), 43_200);
    // 10 ms => 100 pkt/s * 72 B * 8 = 57_600 bps overhead
    assert_eq!(effective_opus_bitrate_bps(64_000, Some(90_000), 10), 32_400);
    // Server cap below overhead clamps to MIN_OPUS_BITRATE_BPS (6_000)
    assert_eq!(effective_opus_bitrate_bps(64_000, Some(20_000), 10), 6_000);
    // Configured bitrate caps output even when server allows more
    assert_eq!(
        effective_opus_bitrate_bps(32_000, Some(256_000), 20),
        32_000
    );
    // Upper clamp to 192_000 when no server cap
    assert_eq!(effective_opus_bitrate_bps(320_000, None, 20), 192_000);
    // Lower clamp to 6_000 when configured too low
    assert_eq!(effective_opus_bitrate_bps(1_000, None, 20), 6_000);
}

#[test]
fn link_stats_mapping_covers_udp_and_tcp() {
    let udp = LinkStats {
        transport: Transport::Udp,
        loss: 0.05,
        rtt: Some(Duration::from_millis(24)),
        crypt: CryptStats {
            good: 100,
            late: 3,
            lost: 5,
            resync: 2,
        },
        oversized: 0,
        audio_sent: 50,
        audio_received: 100,
    };
    let mapped = link_stats_to_metrics(&udp);
    assert_eq!(mapped.transport, VoiceTransportKind::Udp);
    assert_eq!(mapped.rtt_ms, Some(24));
    assert_eq!(mapped.packets_good, 100);
    assert_eq!(mapped.packets_late, 3);
    assert_eq!(mapped.packets_lost, 5);
    assert_eq!(mapped.resync_count, 2);
    let ping = link_stats_to_udp_ping(&udp).expect("udp ping");
    assert_eq!(ping.packets, 100);
    assert!((ping.avg_ms - 24.0).abs() < 0.01);

    let tcp = LinkStats {
        transport: Transport::Tcp,
        rtt: None,
        ..udp
    };
    assert_eq!(
        transport_to_kind(tcp.transport),
        VoiceTransportKind::TcpTunnel
    );
    assert_eq!(link_stats_to_metrics(&tcp).rtt_ms, None);
    assert!(link_stats_to_udp_ping(&tcp).is_none());
}

#[test]
fn opus_encoder_respects_vbr_cbr_frame_sizes_and_decoder_plc() {
    let mut enc_vbr = OpusVoiceEncoder::new(20, 48_000, true, Some(72_000)).expect("enc vbr");
    assert!(enc_vbr.query_vbr().expect("vbr"));
    assert_eq!(enc_vbr.effective_bitrate_bps(), 43_200);
    assert_eq!(enc_vbr.query_bitrate_bps().expect("bitrate"), 43_200);
    assert_eq!(enc_vbr.frame_samples(), SAMPLES_PER_20MS);

    let mut enc_cbr = OpusVoiceEncoder::new(10, 40_000, false, None).expect("enc cbr");
    assert!(!enc_cbr.query_vbr().expect("cbr"));
    assert_eq!(enc_cbr.frame_samples(), SAMPLES_PER_10MS);

    let mut pkt = Vec::new();
    let pcm_20 = sine_frame(SAMPLES_PER_20MS, 440.0);
    let len = enc_vbr
        .encode_frame(&pcm_20, &mut pkt)
        .expect("encode 20ms");
    assert!(len > 0);

    let mut dec_mono = OpusVoiceDecoder::new(OpusVoiceChannels::Mono).expect("mono dec");
    let mut decoded = Vec::new();
    let n = dec_mono.decode_packet(&pkt, &mut decoded).expect("decode");
    assert_eq!(n, SAMPLES_PER_20MS);
    assert_eq!(decoded.len(), SAMPLES_PER_20MS);

    let mut plc = Vec::new();
    let plc_n = dec_mono
        .decode_plc(SAMPLES_PER_20MS, &mut plc)
        .expect("plc");
    assert_eq!(plc_n, SAMPLES_PER_20MS);
    assert_eq!(plc.len(), SAMPLES_PER_20MS);

    let mut dec_stereo = OpusVoiceDecoder::new(OpusVoiceChannels::Stereo).expect("stereo dec");
    let n_st = dec_stereo
        .decode_packet(&pkt, &mut decoded)
        .expect("decode stereo");
    assert_eq!(n_st, SAMPLES_PER_20MS);
    assert_eq!(decoded.len(), SAMPLES_PER_20MS * 2);
}

#[test]
fn outbound_packetizer_stride_targets_and_terminator() {
    let mut p10 = OutboundPacketizer::new(10).expect("10ms");
    assert_eq!(p10.frames_per_packet(), 1);
    p10.set_target(12).expect("valid whisper target");
    assert!(p10.set_target(VOICE_TARGET_MAX + 1).is_err());

    let a = p10.packetize(Bytes::from_static(b"a"), false);
    assert_eq!(a.frames, 1);
    assert_eq!(a.target, 12);
    assert!(!a.is_last);
    assert_eq!(p10.next_seq(), 1);
    assert!(p10.is_transmitting());

    let term = p10.finish_transmission().expect("terminator");
    assert!(term.is_last);
    assert!(term.payload.is_empty());
    assert_eq!(p10.next_seq(), 2);
    assert!(!p10.is_transmitting());
    assert!(p10.finish_transmission().is_none());

    let mut p20 = OutboundPacketizer::new(20).expect("20ms");
    assert_eq!(p20.frames_per_packet(), 2);
    let b = p20.packetize(Bytes::from_static(b"b"), false);
    assert_eq!(b.frames, 2);
    assert_eq!(p20.next_seq(), 2);
}

#[test]
fn pipeline_capture_playback_and_mute_deaf_suppression() {
    let pipeline = LiveVoicePipeline::new(VoicePipelineConfig {
        jitter_target_ms: 20,
        ..VoicePipelineConfig::default()
    })
    .expect("pipeline");

    // Debug must never expose OCB2 key material
    let dbg = format!("{pipeline:?}");
    assert!(dbg.contains("[REDACTED]"));

    let (tap_tx, mut tap_rx) = mpsc::unbounded_channel::<OutgoingAudio>();
    pipeline.set_outgoing_tap(Some(tap_tx));
    pipeline.set_active_target(7);
    assert_eq!(pipeline.active_target(), 7);

    // TX capture produces whisper target 7, 20 ms stride (frames = 2)
    let pcm = sine_frame(SAMPLES_PER_20MS, 440.0);
    pipeline.push_capture_pcm(&pcm, true).expect("tx 1");
    let pkt1 = tap_rx.try_recv().expect("pkt1");
    assert_eq!(pkt1.target, 7);
    assert_eq!(pkt1.frames, 2);
    assert!(!pkt1.is_last);

    // self_mute suppresses TX and immediately emits is_last terminator
    pipeline.set_self_mute(true);
    let term = tap_rx.try_recv().expect("mute terminator");
    assert!(term.is_last);
    pipeline.push_capture_pcm(&pcm, true).expect("suppressed");
    assert!(tap_rx.try_recv().is_err());

    // Unmute, speak, then self_deaf suppresses TX + emits terminator
    pipeline.set_self_mute(false);
    pipeline.push_capture_pcm(&pcm, true).expect("tx 2");
    let pkt2 = tap_rx.try_recv().expect("pkt2");
    assert!(!pkt2.is_last);
    pipeline.set_self_deaf(true);
    let term2 = tap_rx.try_recv().expect("deaf terminator");
    assert!(term2.is_last);
    pipeline
        .push_capture_pcm(&pcm, true)
        .expect("deaf suppressed");
    assert!(tap_rx.try_recv().is_err());

    // Undeafen for RX test
    pipeline.set_self_deaf(false);
    let t0 = Instant::now();
    pipeline
        .ingest_voice_packet(
            VoicePacket {
                session: 42,
                seq: 0,
                payload: pkt1.payload,
                is_last: false,
                via_listener: false,
                whisper: None,
                positional: None,
                transport: Transport::Udp,
            },
            t0,
        )
        .expect("ingest");

    let mut out: Vec<SpeakerPcmFrame> = Vec::new();
    let tr = pipeline.pull_playback_pcm(&mut out, t0);
    assert_eq!(tr, vec![(42, true)]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].session_id, 42);
    assert_eq!(out[0].pcm.len(), SAMPLES_PER_10MS);

    // Enabling self_deaf drains active speakers and emits (42, false) with empty/silent output
    pipeline.set_self_deaf(true);
    let tr_deaf = pipeline.pull_playback_pcm(&mut out, t0 + Duration::from_millis(20));
    assert_eq!(tr_deaf, vec![(42, false)]);
    assert!(out.is_empty());
}

#[test]
fn pipeline_applies_audio_settings_bandwidth_and_target_clamping() {
    let pipeline = LiveVoicePipeline::new(VoicePipelineConfig::default()).expect("pipeline");
    pipeline.update_server_max_bandwidth(Some(72_000));
    assert_eq!(pipeline.effective_bitrate_bps(), 40_000);

    let settings = AudioSettings {
        opus_frame_ms: 10,
        opus_bitrate_bps: 64_000,
        opus_vbr: false,
        ..AudioSettings::default()
    };
    pipeline.apply_audio_settings(&settings).expect("apply");
    // 10 ms overhead is 57_600 -> 72_000 - 57_600 = 14_400
    assert_eq!(pipeline.effective_bitrate_bps(), 14_400);

    let (tap_tx, mut tap_rx) = mpsc::unbounded_channel();
    pipeline.set_outgoing_tap(Some(tap_tx));
    pipeline.set_active_target(255);
    assert_eq!(pipeline.active_target(), VOICE_TARGET_MAX);

    let pcm10 = sine_frame(SAMPLES_PER_10MS, 440.0);
    pipeline.push_capture_pcm(&pcm10, true).expect("tx 10ms");
    let pkt = tap_rx.try_recv().expect("pkt");
    assert_eq!(pkt.frames, 1);
    assert_eq!(pkt.target, VOICE_TARGET_MAX);
}

#[test]
fn detach_transport_clears_rx_and_resets_metrics_cache() {
    let pipeline = LiveVoicePipeline::new(VoicePipelineConfig {
        jitter_target_ms: 20,
        ..VoicePipelineConfig::default()
    })
    .expect("pipeline");
    let t0 = Instant::now();
    let _ = pipeline
        .ingest_voice_event(
            mumble_client_protocol::voice::VoiceEvent::TransportChanged(Transport::Udp),
            t0,
        )
        .expect("transport event");
    let mut enc = OpusVoiceEncoder::new(20, 48_000, true, None).expect("enc");
    let mut pkt = Vec::new();
    enc.encode_frame(&sine_frame(SAMPLES_PER_20MS, 440.0), &mut pkt)
        .expect("encode");
    pipeline
        .ingest_voice_packet(
            VoicePacket {
                session: 9,
                seq: 0,
                payload: Bytes::from(pkt),
                is_last: false,
                via_listener: false,
                whisper: None,
                positional: None,
                transport: Transport::Udp,
            },
            t0,
        )
        .expect("ingest");

    pipeline.detach_transport();

    let metrics = pipeline.metrics();
    assert_eq!(metrics.transport, VoiceTransportKind::TcpTunnel);
    assert_eq!(metrics.rtt_ms, None);
    let mut out = Vec::new();
    assert!(pipeline.pull_playback_pcm(&mut out, t0).is_empty());
    assert!(out.is_empty());
}
