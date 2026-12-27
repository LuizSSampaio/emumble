use std::time::{Duration, Instant};

use bytes::Bytes;
use mumble_client_protocol::voice::{Transport, VoicePacket};

use crate::voice::jitter::{JitterConfig, SpeakerJitterBuffer};
use crate::voice::opus_codec::{
    OPUS_SAMPLE_RATE_HZ, OpusVoiceChannels, OpusVoiceEncoder, SAMPLES_PER_10MS,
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
