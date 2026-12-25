use std::time::Duration;

use bytes::Bytes;
use emumble_core::error::EmumbleError;
use emumble_core::events::VoiceTransportKind;
use mumble_client_protocol::voice::{CryptStats, LinkStats, Transport, VOICE_TARGET_MAX};

use crate::voice::error::VoiceError;
use crate::voice::failover::{
    effective_opus_bitrate_bps, link_stats_to_metrics, link_stats_to_udp_ping, transport_to_kind,
};
use crate::voice::opus_codec::{
    OPUS_SAMPLE_RATE_HZ, OpusVoiceChannels, OpusVoiceDecoder, OpusVoiceEncoder, SAMPLES_PER_10MS,
    SAMPLES_PER_20MS,
};
use crate::voice::packetizer::OutboundPacketizer;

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
