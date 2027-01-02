//! Unit tests for per-speaker adaptive Opus jitter buffer, overflow, and streaming playout.

use std::time::{Duration, Instant};

use bytes::Bytes;
use mumble_client_protocol::voice::{Transport, VoicePacket};

use crate::voice::{
    JitterBufferPool, JitterConfig, MAX_JITTER_LATENCY_MS, MIN_JITTER_LATENCY_MS,
    OPUS_SAMPLE_RATE_HZ, OpusVoiceChannels, OpusVoiceEncoder, SAMPLES_PER_10MS,
    SpeakerJitterBuffer, SpeakerPcmFrame,
};

fn encode_tone(enc: &mut OpusVoiceEncoder, freq: f32) -> Bytes {
    let samples = enc.frame_samples();
    let pcm: Vec<f32> = (0..samples)
        .map(|i| {
            (2.0 * std::f32::consts::PI * freq * (i as f32) / OPUS_SAMPLE_RATE_HZ as f32).sin()
                * 0.3
        })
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
fn sequence_wraparound_and_strides_10ms_and_20ms() {
    let t0 = Instant::now();
    // 20 ms stride wrapping across u64::MAX -> 1
    let mut enc20 = OpusVoiceEncoder::new(20, 48_000, true, None).expect("enc20");
    let cfg = JitterConfig {
        target_latency_ms: 20,
        ..JitterConfig::default()
    };
    let mut jb = SpeakerJitterBuffer::new(7, OpusVoiceChannels::Mono, cfg).expect("jb");

    let seqs = [u64::MAX - 3, u64::MAX - 1, 0, 2];
    // Push out of order across wraparound boundary!
    jb.push(pkt(7, seqs[2], encode_tone(&mut enc20, 440.0), false), t0);
    jb.push(pkt(7, seqs[0], encode_tone(&mut enc20, 440.0), false), t0);
    jb.push(pkt(7, seqs[3], encode_tone(&mut enc20, 440.0), true), t0);
    jb.push(pkt(7, seqs[1], encode_tone(&mut enc20, 440.0), false), t0);

    let mut frames = 0;
    for step in 0..8 {
        let out = jb
            .pull(t0 + Duration::from_millis(step * 10))
            .expect("10 ms frame");
        let f = out.frame.expect("pcm");
        assert!(!f.is_plc && !f.is_silence);
        assert_eq!(f.pcm.len(), SAMPLES_PER_10MS);
        frames += 1;
    }
    assert_eq!(frames, 8);
    assert!(!jb.is_speaking());

    // 10 ms stride across wraparound
    let mut enc10 = OpusVoiceEncoder::new(10, 40_000, true, None).expect("enc10");
    let mut jb10 = SpeakerJitterBuffer::new(
        8,
        OpusVoiceChannels::Mono,
        JitterConfig {
            target_latency_ms: 20,
            default_frame_ms: 10,
            ..JitterConfig::default()
        },
    )
    .expect("jb10");
    for (idx, seq) in [u64::MAX - 1, u64::MAX, 0, 1].into_iter().enumerate() {
        jb10.push(pkt(8, seq, encode_tone(&mut enc10, 330.0), idx == 3), t0);
    }
    for step in 0..4 {
        let out = jb10
            .pull(t0 + Duration::from_millis(step * 10))
            .expect("10ms frame");
        assert_eq!(out.frame.expect("pcm").pcm.len(), SAMPLES_PER_10MS);
    }
    assert!(!jb10.is_speaking());
}

#[test]
fn duplicate_and_late_packets_are_discarded() {
    let t0 = Instant::now();
    let mut enc = OpusVoiceEncoder::new(20, 40_000, true, None).expect("enc");
    let mut jb = SpeakerJitterBuffer::new(
        3,
        OpusVoiceChannels::Mono,
        JitterConfig {
            target_latency_ms: 20,
            ..JitterConfig::default()
        },
    )
    .expect("jb");

    let p0 = encode_tone(&mut enc, 440.0);
    let p2 = encode_tone(&mut enc, 440.0);
    let p4 = encode_tone(&mut enc, 440.0);
    jb.push(pkt(3, 0, p0.clone(), false), t0);
    jb.push(pkt(3, 0, p0, false), t0); // duplicate in buffer
    assert_eq!(jb.duplicates_discarded(), 1);

    jb.push(pkt(3, 2, p2.clone(), false), t0 + Duration::from_millis(20));
    jb.push(pkt(3, 4, p4, false), t0 + Duration::from_millis(40));

    let f0 = jb.pull(t0).expect("seq 0 first half");
    assert_eq!(f0.speaking_transition, Some(true));
    let f0_tail = jb.pull(t0 + Duration::from_millis(10)).expect("seq 0 tail");
    assert_eq!(f0_tail.speaking_transition, None);
    let f2 = jb
        .pull(t0 + Duration::from_millis(20))
        .expect("seq 2 first half");
    assert_eq!(f2.speaking_transition, None);
    let _f2_tail = jb.pull(t0 + Duration::from_millis(30)).expect("seq 2 tail");

    // Late arrival for seq 2 after seq 2 was already played
    jb.push(pkt(3, 2, p2, false), t0 + Duration::from_millis(30));
    assert_eq!(jb.late_discarded(), 1);
}

#[test]
fn adaptive_delay_clamped_20_to_80_and_holds_until_target() {
    let t0 = Instant::now();
    let mut enc = OpusVoiceEncoder::new(20, 40_000, true, None).expect("enc");
    let mut jb = SpeakerJitterBuffer::new(
        5,
        OpusVoiceChannels::Mono,
        JitterConfig {
            target_latency_ms: 150, // clamped to 80
            ..JitterConfig::default()
        },
    )
    .expect("jb");
    assert_eq!(jb.target_latency_ms(), MAX_JITTER_LATENCY_MS);
    jb.set_target_latency_ms(5); // clamped to 20
    assert_eq!(jb.target_latency_ms(), MIN_JITTER_LATENCY_MS);

    jb.set_target_latency_ms(60);
    jb.push(pkt(5, 0, encode_tone(&mut enc, 440.0), false), t0);
    // Only 20 ms buffered and 0 ms elapsed -> held for 60 ms target
    assert!(jb.pull(t0 + Duration::from_millis(10)).is_none());
    // Push 2 more packets -> 60 ms buffered -> ready!
    jb.push(
        pkt(5, 2, encode_tone(&mut enc, 440.0), false),
        t0 + Duration::from_millis(20),
    );
    jb.push(
        pkt(5, 4, encode_tone(&mut enc, 440.0), false),
        t0 + Duration::from_millis(40),
    );
    assert!(jb.pull(t0 + Duration::from_millis(40)).is_some());

    // Jittery arrivals nudge effective latency up (still <= 80 ms)
    jb.push(
        pkt(5, 6, encode_tone(&mut enc, 440.0), false),
        t0 + Duration::from_millis(95),
    );
    assert!((20..=80).contains(&jb.effective_latency_ms()));
}

#[test]
fn plc_on_gap_then_terminator_and_timeout_stop_speaking() {
    let t0 = Instant::now();
    let mut enc = OpusVoiceEncoder::new(20, 40_000, true, None).expect("enc");
    let mut pool = JitterBufferPool::new(
        OpusVoiceChannels::Mono,
        JitterConfig {
            target_latency_ms: 20,
            max_plc_frames: 2,
            inactivity_timeout: Duration::from_millis(120),
            default_frame_ms: 20,
        },
    );

    // Push seq 0 and seq 4 (missing seq 2 -> PLC)
    pool.push(pkt(10, 0, encode_tone(&mut enc, 440.0), false), t0)
        .expect("push 0");
    pool.push(
        pkt(10, 4, encode_tone(&mut enc, 440.0), false),
        t0 + Duration::from_millis(40),
    )
    .expect("push 4");

    let mut out: Vec<SpeakerPcmFrame> = Vec::new();
    let tr0 = pool.pull(&mut out, t0);
    assert_eq!(tr0, vec![(10, true)]);
    assert!(!out[0].is_plc);
    out.clear();
    let tr0_tail = pool.pull(&mut out, t0 + Duration::from_millis(10));
    assert!(tr0_tail.is_empty());
    assert!(!out[0].is_plc);

    out.clear();
    let tr_plc = pool.pull(&mut out, t0 + Duration::from_millis(20));
    assert!(tr_plc.is_empty());
    assert!(out[0].is_plc);
    assert_eq!(pool.speaker(10).unwrap().plc_frames_generated(), 1);
    out.clear();
    assert!(
        pool.pull(&mut out, t0 + Duration::from_millis(30))
            .is_empty()
    );
    assert!(out[0].is_plc);

    out.clear();
    pool.pull(&mut out, t0 + Duration::from_millis(40));
    assert!(!out[0].is_plc);
    out.clear();
    pool.pull(&mut out, t0 + Duration::from_millis(50));
    assert!(!out[0].is_plc);

    // Empty terminator ends talkspurt with silence + speaking: false
    pool.push(
        pkt(10, 6, Bytes::new(), true),
        t0 + Duration::from_millis(60),
    )
    .expect("push term");
    out.clear();
    let tr_end = pool.pull(&mut out, t0 + Duration::from_millis(60));
    assert_eq!(tr_end, vec![(10, false)]);
    assert!(out[0].is_silence);
    assert!(!pool.speaker(10).unwrap().is_speaking());

    // Start new talkspurt without terminator -> inactivity timeout ends speaking
    pool.push(
        pkt(10, 10, encode_tone(&mut enc, 440.0), false),
        t0 + Duration::from_millis(200),
    )
    .expect("push 10");
    out.clear();
    assert_eq!(
        pool.pull(&mut out, t0 + Duration::from_millis(200)),
        vec![(10, true)]
    );
    out.clear();
    assert!(
        pool.pull(&mut out, t0 + Duration::from_millis(210))
            .is_empty()
    );
    out.clear();
    let tr_timeout = pool.pull(&mut out, t0 + Duration::from_millis(400));
    assert_eq!(tr_timeout, vec![(10, false)]);
    assert!(out[0].is_silence);

    // remove_speaker reports true only while speaking
    pool.push(
        pkt(11, 0, encode_tone(&mut enc, 440.0), false),
        t0 + Duration::from_millis(500),
    )
    .expect("push 11");
    out.clear();
    pool.pull(&mut out, t0 + Duration::from_millis(500));
    assert!(pool.remove_speaker(11));
    assert!(!pool.remove_speaker(11));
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
                "missing_slot={missing_slot} step={step} should not trigger PLC"
            );
            assert!(!f.is_silence);
        }
        assert_eq!(jb_mid.late_discarded(), 0);
        assert_eq!(jb_mid.plc_frames_generated(), 0);
    }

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

#[test]
fn streaming_20ms_packets_at_10ms_playout_has_no_gaps_or_drops() {
    let t0 = Instant::now();
    let mut enc = OpusVoiceEncoder::new(20, 40_000, true, None).expect("enc20");
    let mut jb = SpeakerJitterBuffer::new(
        12,
        OpusVoiceChannels::Mono,
        JitterConfig {
            target_latency_ms: 20,
            ..JitterConfig::default()
        },
    )
    .expect("jb");

    let mut next_seq = 0u64;
    let mut pushed = 0usize;
    let mut pulled = 0usize;
    for step in 0..20u64 {
        let now = t0 + Duration::from_millis(step * 10);
        if step.is_multiple_of(2) {
            let is_last = step == 18;
            jb.push(
                pkt(12, next_seq, encode_tone(&mut enc, 440.0), is_last),
                now,
            );
            next_seq += 2;
            pushed += 1;
        }
        let out = jb.pull(now).expect("streaming frame");
        let frame = out.frame.expect("pcm");
        assert_eq!(frame.pcm.len(), SAMPLES_PER_10MS);
        assert!(!frame.is_plc && !frame.is_silence);
        pulled += 1;
    }
    assert_eq!(pushed, 10);
    assert_eq!(pulled, 20);
    assert_eq!(jb.late_discarded(), 0);
    assert_eq!(jb.plc_frames_generated(), 0);
    assert!(!jb.is_speaking());
}
