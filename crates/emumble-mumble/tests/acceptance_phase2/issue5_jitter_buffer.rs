//! Acceptance tests for Issue #5: Jitter buffer reorder, PLC, terminator, and wraparound.

use std::time::{Duration, Instant};

use bytes::Bytes;
use emumble_mumble::voice::jitter::{JitterBufferPool, JitterConfig};
use emumble_mumble::voice::opus_codec::{OpusVoiceChannels, OpusVoiceEncoder};
use emumble_mumble::voice::{LiveVoicePipeline, VoicePipelineConfig};
use mumble_client_protocol::voice::{Transport, VoicePacket};

use super::harness::tone_pcm;

#[test]
fn jitter_buffer_reorder_plc_terminator_and_wraparound() {
    let mut enc = OpusVoiceEncoder::new(20, 48_000, true, None).unwrap();
    let mut opus = Vec::new();
    enc.encode_frame(&tone_pcm(), &mut opus).unwrap();
    let opus = Bytes::from(opus);
    let make_pkt = |seq: u64, is_last: bool| VoicePacket {
        session: 11,
        seq,
        payload: opus.clone(),
        is_last,
        via_listener: false,
        whisper: None,
        positional: None,
        transport: Transport::Udp,
    };

    // Reorder + PLC + Terminator via JitterBufferPool
    let cfg = JitterConfig {
        target_latency_ms: 20,
        default_frame_ms: 20,
        ..JitterConfig::default()
    };
    let mut pool = JitterBufferPool::new(OpusVoiceChannels::Mono, cfg);
    let t0 = Instant::now();
    pool.push(make_pkt(2, false), t0).unwrap();
    pool.push(make_pkt(0, false), t0).unwrap();
    pool.push(make_pkt(6, true), t0).unwrap(); // seq=4 missing -> triggers PLC!

    let mut out = Vec::new();
    assert_eq!(pool.pull(&mut out, t0), vec![(11, true)]); // seq=0
    assert!(pool.pull(&mut out, t0).is_empty()); // seq=2 reordered in
    assert!(pool.pull(&mut out, t0).is_empty()); // seq=4 PLC
    assert_eq!(pool.pull(&mut out, t0), vec![(11, false)]); // seq=6 terminator
    assert!(pool.speaker(11).unwrap().plc_frames_generated() >= 1);
    assert_eq!(pool.speaker(11).unwrap().late_discarded(), 0);
    assert_eq!(out.len(), 4);

    // u64::MAX wraparound via LiveVoicePipeline
    let pipe = LiveVoicePipeline::new(VoicePipelineConfig::default()).unwrap();
    let t1 = Instant::now();
    for (seq, last) in [
        (u64::MAX - 3, false),
        (u64::MAX - 1, false),
        (0, false),
        (2, true),
    ] {
        pipe.ingest_voice_packet(make_pkt(seq, last), t1).unwrap();
    }
    let mut wrap_out = Vec::new();
    let mut saw_start = false;
    let mut saw_stop = false;
    for _ in 0..5 {
        for (s, speaking) in pipe.pull_playback_pcm(&mut wrap_out, t1 + Duration::from_millis(60)) {
            if s == 11 && speaking {
                saw_start = true;
            }
            if s == 11 && !speaking {
                saw_stop = true;
            }
        }
    }
    assert!(saw_start && saw_stop);
    assert_eq!(wrap_out.len(), 4);
}
