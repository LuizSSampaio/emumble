use std::time::{Duration, Instant};

use bytes::Bytes;
use mumble_client_protocol::voice::{Transport, VoicePacket};

use crate::voice::jitter::{JitterConfig, SpeakerJitterBuffer};
use crate::voice::opus_codec::{OpusVoiceChannels, OpusVoiceEncoder, SAMPLES_PER_10MS};

fn encode_tone(enc: &mut OpusVoiceEncoder, freq: f32) -> Bytes {
    let samples = enc.frame_samples();
    let pcm: Vec<f32> = (0..samples)
        .map(|i| (2.0 * std::f32::consts::PI * freq * (i as f32) / 48_000.0).sin() * 0.3)
        .collect();
    let mut out = Vec::new();
    enc.encode_frame(&pcm, &mut out).expect("encode");
    Bytes::from(out)
}

fn pkt(session: u32, seq: u64, payload: Bytes, is_last: bool) -> VoicePacket {
    VoicePacket {
        session,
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
fn overflow_out_of_order_insert_at_front_middle_and_tail_preserves_order() {
    let t0 = Instant::now();
    let mut enc = OpusVoiceEncoder::new(20, 40_000, true, None).expect("enc");
    let cfg = JitterConfig {
        target_latency_ms: 20,
        ..JitterConfig::default()
    };

    // Case 1: insert_idx == 1 (hole right after dropped front)
    let mut jb = SpeakerJitterBuffer::new(1, OpusVoiceChannels::Mono, cfg.clone()).expect("jb");
    jb.push(pkt(1, 0, encode_tone(&mut enc, 220.0), false), t0);
    for i in 2..65u64 {
        jb.push(pkt(1, i * 2, encode_tone(&mut enc, 440.0), false), t0);
    }
    assert_eq!(jb.queued_packets(), 64);

    // Distinct frequency for seq 2 and seq 4 so we can verify order directly or via PLC/late counters
    jb.push(pkt(1, 2, encode_tone(&mut enc, 330.0), false), t0);
    assert_eq!(jb.queued_packets(), 64);
    assert_eq!(jb.late_discarded(), 0);

    for step in 0..128u64 {
        let out = jb
            .pull(t0 + Duration::from_millis(step * 10))
            .expect("frame");
        let f = out.frame.expect("pcm");
        assert!(!f.is_plc, "step {step} should not trigger PLC");
        assert!(!f.is_silence);
    }
    assert_eq!(jb.late_discarded(), 0);
    assert_eq!(jb.plc_frames_generated(), 0);

    // Case 2: insert_idx == 32 (middle hole) and insert_idx == 63 (before last item)
    for missing_slot in [32u64, 63u64] {
        let mut jb_mid =
            SpeakerJitterBuffer::new(2, OpusVoiceChannels::Mono, cfg.clone()).expect("jb_mid");
        for i in 0..65u64 {
            if i == missing_slot {
                continue;
            }
            jb_mid.push(pkt(2, i * 2, encode_tone(&mut enc, 440.0), false), t0);
        }
        assert_eq!(jb_mid.queued_packets(), 64);

        // Insert missing slot when queue is full; seq 0 is dropped, missing_slot*2 goes before (missing_slot+1)*2
        jb_mid.push(
            pkt(2, missing_slot * 2, encode_tone(&mut enc, 440.0), false),
            t0,
        );
        assert_eq!(jb_mid.queued_packets(), 64);

        for step in 0..128u64 {
            let out = jb_mid
                .pull(t0 + Duration::from_millis(step * 10))
                .expect("frame");
            let f = out.frame.expect("pcm");
            assert!(
                !f.is_plc,
                "slot {missing_slot} step {step} must play in order without PLC"
            );
        }
        assert_eq!(jb_mid.late_discarded(), 0);
        assert_eq!(jb_mid.plc_frames_generated(), 0);
    }
}

#[test]
fn overflow_older_than_front_discarded_and_wraparound_preserves_order() {
    let t0 = Instant::now();
    let mut enc = OpusVoiceEncoder::new(20, 40_000, true, None).expect("enc");
    let cfg = JitterConfig {
        target_latency_ms: 20,
        ..JitterConfig::default()
    };

    // Older than front (insert_idx == 0) is discarded as late without dropping queue front
    let mut jb = SpeakerJitterBuffer::new(3, OpusVoiceChannels::Mono, cfg.clone()).expect("jb");
    for i in 1..=64u64 {
        jb.push(pkt(3, i * 2, encode_tone(&mut enc, 440.0), false), t0);
    }
    jb.push(pkt(3, 0, encode_tone(&mut enc, 440.0), false), t0);
    assert_eq!(jb.queued_packets(), 64);
    assert_eq!(jb.late_discarded(), 1);

    // Wraparound across u64::MAX with hole at u64::MAX - 1
    let mut jb_wrap = SpeakerJitterBuffer::new(4, OpusVoiceChannels::Mono, cfg).expect("jb_wrap");
    jb_wrap.push(
        pkt(4, u64::MAX - 3, encode_tone(&mut enc, 440.0), false),
        t0,
    );
    for i in 0..63u64 {
        jb_wrap.push(pkt(4, i * 2, encode_tone(&mut enc, 440.0), false), t0);
    }
    assert_eq!(jb_wrap.queued_packets(), 64);

    jb_wrap.push(
        pkt(4, u64::MAX - 1, encode_tone(&mut enc, 440.0), false),
        t0,
    );
    assert_eq!(jb_wrap.queued_packets(), 64);
    for step in 0..128u64 {
        let out = jb_wrap
            .pull(t0 + Duration::from_millis(step * 10))
            .expect("wrap frame");
        assert!(!out.frame.expect("pcm").is_plc);
    }
    assert_eq!(jb_wrap.late_discarded(), 0);
}

#[test]
fn overflow_clamps_next_play_seq_when_new_front_is_closer_than_dropped_stride() {
    let t0 = Instant::now();
    let mut enc20 = OpusVoiceEncoder::new(20, 40_000, true, None).expect("enc20");
    let mut enc10 = OpusVoiceEncoder::new(10, 40_000, true, None).expect("enc10");
    let cfg = JitterConfig {
        target_latency_ms: 20,
        ..JitterConfig::default()
    };
    let mut jb = SpeakerJitterBuffer::new(5, OpusVoiceChannels::Mono, cfg).expect("jb");

    // Dropped seq 0 is 20ms (frames_10ms = 2), followed by 10ms packets starting at seq 2
    jb.push(pkt(5, 0, encode_tone(&mut enc20, 440.0), false), t0);
    for seq in 2..65u64 {
        jb.push(pkt(5, seq, encode_tone(&mut enc10, 440.0), false), t0);
    }
    assert_eq!(jb.queued_packets(), 64);

    // Out-of-order seq 1 (10ms) arrives: seq 0 is dropped, next_play_seq must clamp to 1 (not 2)
    jb.push(pkt(5, 1, encode_tone(&mut enc10, 440.0), false), t0);
    assert_eq!(jb.queued_packets(), 64);

    let first = jb.pull(t0).expect("first frame").frame.expect("pcm");
    assert!(!first.is_plc);
    assert_eq!(first.pcm.len(), SAMPLES_PER_10MS);
    assert_eq!(jb.late_discarded(), 0);
}
