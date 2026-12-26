use std::thread;

use super::{dft_magnitude_at_hz, generate_sine, interleave_stereo_from_mono};
use crate::{
    CaptureResampler, INTERNAL_FRAME_SAMPLES_MONO, INTERNAL_SAMPLE_RATE_HZ, PlaybackResampler,
    spsc_ring,
};

#[test]
fn spsc_ring_overrun_and_underrun_counters_are_deterministic() {
    assert!(spsc_ring(0).is_err());

    let (mut producer, mut consumer) = spsc_ring(8).expect("valid capacity");
    assert_eq!(producer.capacity(), 8);
    assert_eq!(consumer.capacity(), 8);
    assert_eq!(producer.available_write(), 8);
    assert_eq!(consumer.available_samples(), 0);

    // Partial read fails cleanly without corrupting buffer.
    let mut out4 = [99.0_f32; 4];
    assert!(!consumer.pop_exact(&mut out4));
    assert_eq!(out4, [99.0; 4]);
    assert_eq!(consumer.underrun_count(), 1);

    // Push 6 samples, verify pop_exact fails for 8 but succeeds for 4 then pop_or_zero.
    assert_eq!(
        producer.push_samples_zero_alloc(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
        6
    );
    let mut out8 = [0.0_f32; 8];
    assert!(!consumer.pop_exact(&mut out8));
    assert_eq!(consumer.underrun_count(), 2);

    assert!(consumer.pop_exact(&mut out4));
    assert_eq!(out4, [1.0, 2.0, 3.0, 4.0]);

    // Remaining 2 samples + 2 zero-padded via pop_or_zero -> increments underrun_count.
    assert_eq!(consumer.pop_or_zero(&mut out4), 2);
    assert_eq!(out4, [5.0, 6.0, 0.0, 0.0]);
    assert_eq!(consumer.underrun_count(), 3);

    // Overrun: pushing 12 into capacity 8 writes 8 and drops 4.
    let input12: Vec<f32> = (0..12).map(|i| i as f32).collect();
    assert_eq!(producer.push_samples_zero_alloc(&input12), 8);
    assert_eq!(producer.overrun_count(), 1);
    assert_eq!(producer.dropped_samples(), 4);
    assert_eq!(consumer.discard(3), 3);
    assert_eq!(consumer.available_samples(), 5);
    assert_eq!(consumer.clear(), 5);
    assert_eq!(consumer.available_samples(), 0);
}

#[test]
fn spsc_ring_concurrent_producer_consumer_stress() {
    const TOTAL_SAMPLES: usize = 120_000;
    let (mut producer, mut consumer) = spsc_ring(1024).expect("valid capacity");

    let prod_handle = thread::spawn(move || {
        let mut next = 0usize;
        let mut chunk = [0.0_f32; 137];
        while next < TOTAL_SAMPLES {
            let count = (TOTAL_SAMPLES - next).min(chunk.len());
            for (i, slot) in chunk[..count].iter_mut().enumerate() {
                *slot = (next + i) as f32;
            }
            let mut off = 0;
            while off < count {
                let wrote = producer.push_samples_zero_alloc(&chunk[off..count]);
                if wrote == 0 {
                    thread::yield_now();
                } else {
                    off += wrote;
                }
            }
            next += count;
        }
    });

    let mut received = Vec::with_capacity(TOTAL_SAMPLES);
    let mut scratch = [0.0_f32; 211];
    while received.len() < TOTAL_SAMPLES {
        let n = consumer.pop_partial(&mut scratch);
        if n == 0 {
            thread::yield_now();
        } else {
            received.extend_from_slice(&scratch[..n]);
        }
    }

    prod_handle.join().expect("producer thread completes");
    assert_eq!(received.len(), TOTAL_SAMPLES);
    for (idx, &val) in received.iter().enumerate() {
        assert_eq!(val, idx as f32, "sample mismatch at {idx}");
    }
}

#[test]
fn capture_resampler_48khz_passthrough_is_bit_exact() {
    let mut resampler = CaptureResampler::new(48_000, 1).expect("48k mono");
    let frame = generate_sine(440.0, 0.5, 48_000, INTERNAL_FRAME_SAMPLES_MONO, 0);
    let mut captured = Vec::new();
    resampler
        .push_interleaved(&frame, |out| captured.extend_from_slice(out))
        .expect("push succeeds");
    assert_eq!(captured.len(), INTERNAL_FRAME_SAMPLES_MONO);
    assert_eq!(captured, frame);
}

#[test]
fn capture_resampler_44100_stereo_to_48khz_mono_preserves_sine_frequency() {
    let mut resampler = CaptureResampler::new(44_100, 2).expect("44.1k stereo");
    let mono_441 = generate_sine(440.0, 0.6, 44_100, 44_100 / 2, 0);
    let stereo_441 = interleave_stereo_from_mono(&mono_441);

    let mut out_48k = Vec::new();
    for chunk in stereo_441.chunks(441 * 2) {
        resampler
            .push_interleaved(chunk, |frame| {
                assert_eq!(frame.len(), INTERNAL_FRAME_SAMPLES_MONO);
                out_48k.extend_from_slice(frame);
            })
            .expect("resample succeeds");
    }

    assert!(out_48k.len() >= 20_000);
    let steady = &out_48k[4800..];
    let mag_440 = dft_magnitude_at_hz(steady, INTERNAL_SAMPLE_RATE_HZ, 440.0);
    let mag_880 = dft_magnitude_at_hz(steady, INTERNAL_SAMPLE_RATE_HZ, 880.0);
    let mag_220 = dft_magnitude_at_hz(steady, INTERNAL_SAMPLE_RATE_HZ, 220.0);
    assert!(
        mag_440 > 0.25 && mag_440 > mag_880 * 10.0 && mag_440 > mag_220 * 10.0,
        "expected dominant 440 Hz peak: 440={mag_440}, 880={mag_880}, 220={mag_220}"
    );
}

#[test]
fn resample_96khz_roundtrip_preserves_energy_and_adapts_channels() {
    let mut cap = CaptureResampler::new(96_000, 1).expect("96k mono");
    let sine_96 = generate_sine(1_000.0, 0.5, 96_000, 96_000 / 2, 0);
    let mut out_48 = Vec::new();
    cap.push_interleaved(&sine_96, |f| out_48.extend_from_slice(f))
        .expect("96k->48k succeeds");

    let steady_48 = &out_48[4800..];
    let mag_1k = dft_magnitude_at_hz(steady_48, 48_000, 1_000.0);
    let mag_2k = dft_magnitude_at_hz(steady_48, 48_000, 2_000.0);
    assert!(mag_1k > 0.20 && mag_1k > mag_2k * 10.0);

    let mut play = PlaybackResampler::new(96_000, 2).expect("48k->96k stereo");
    let mut hw_scratch = vec![0.0_f32; play.max_output_samples()];
    let mut out_96_left = Vec::new();
    for frame in out_48.as_chunks::<INTERNAL_FRAME_SAMPLES_MONO>().0 {
        let stereo_48 = interleave_stereo_from_mono(frame);
        let written = play
            .process_48khz_stereo(&stereo_48, &mut hw_scratch)
            .expect("playback resample succeeds");
        for sample in hw_scratch[..written].as_chunks::<2>().0 {
            out_96_left.push(sample[0]);
        }
    }
    let steady_96 = &out_96_left[9600..];
    let mag_96_1k = dft_magnitude_at_hz(steady_96, 96_000, 1_000.0);
    let mag_96_2k = dft_magnitude_at_hz(steady_96, 96_000, 2_000.0);
    assert!(mag_96_1k > 0.18 && mag_96_1k > mag_96_2k * 10.0);

    // Quad channel adaptation at 48 kHz zeroes channels 2 and 3.
    let mut play_quad = PlaybackResampler::new(48_000, 4).expect("48k quad");
    let mut quad_out = vec![1.0_f32; play_quad.max_output_samples()];
    let stereo_in = vec![0.25_f32; INTERNAL_FRAME_SAMPLES_MONO * 2];
    let written = play_quad
        .process_48khz_stereo(&stereo_in, &mut quad_out)
        .expect("quad succeeds");
    assert_eq!(written, INTERNAL_FRAME_SAMPLES_MONO * 4);
    for ch_frame in quad_out[..written].as_chunks::<4>().0 {
        assert_eq!(ch_frame, &[0.25, 0.25, 0.0, 0.0]);
    }
}

#[test]
fn resamplers_sanitize_extreme_and_non_finite_multichannel_inputs() {
    let mut cap = CaptureResampler::new(44_100, 8).unwrap();
    let max_in = vec![f32::MAX; 4_096 * 8];
    cap.push_interleaved(&max_in, |frame| {
        assert!(frame.iter().all(|v| v.is_finite()));
    })
    .unwrap();

    let mut pb = PlaybackResampler::new(44_100, 2).unwrap();
    let mut pb_out = vec![0.0_f32; pb.max_output_samples()];
    let bad_stereo = vec![f32::MAX; INTERNAL_FRAME_SAMPLES_MONO * 2];
    let n = pb.process_48khz_stereo(&bad_stereo, &mut pb_out).unwrap();
    assert!(pb_out[..n].iter().all(|v| v.is_finite()));
}
