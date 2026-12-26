//! Black-box acceptance tests for 44.1/48/96 kHz resampling and lock-free SPSC rings (Issue #6).

use std::thread;

use emumble_audio::{
    CaptureResampler, INTERNAL_FRAME_SAMPLES_MONO, INTERNAL_SAMPLE_RATE_HZ, PlaybackResampler,
    spsc_ring,
};

use crate::helpers::{dft_magnitude, rms_energy, sine_wave};

#[test]
fn capture_resampler_44k1_stereo_and_96k_mono_emit_exact_480_sample_frames() {
    // 44.1 kHz stereo -> 48 kHz mono preserving 1 kHz tone.
    let mut cap_44k1 = CaptureResampler::new(44_100, 2).unwrap();
    assert_eq!(cap_44k1.hw_rate_hz(), 44_100);
    assert_eq!(cap_44k1.hw_channels(), 2);

    let mono_in = sine_wave(1_000.0, 0.7, 44_100, 44_100 / 5, 0);
    let mut stereo_in = Vec::with_capacity(mono_in.len() * 2);
    for s in mono_in {
        stereo_in.push(s);
        stereo_in.push(s);
    }

    let mut out_48k = Vec::new();
    let mut frame_count = 0usize;
    cap_44k1
        .push_interleaved(&stereo_in, |frame| {
            assert_eq!(frame.len(), INTERNAL_FRAME_SAMPLES_MONO);
            frame_count += 1;
            out_48k.extend_from_slice(frame);
        })
        .unwrap();

    assert!(frame_count >= 16, "expected >=16 frames, got {frame_count}");
    let steady = &out_48k[INTERNAL_FRAME_SAMPLES_MONO * 4..];
    let mag_1k = dft_magnitude(steady, INTERNAL_SAMPLE_RATE_HZ, 1_000.0);
    let mag_off = dft_magnitude(steady, INTERNAL_SAMPLE_RATE_HZ, 2_700.0);
    assert!(
        mag_1k > 0.25 && mag_off < mag_1k * 0.1,
        "1k={mag_1k}, off={mag_off}"
    );

    // 96 kHz mono -> 48 kHz mono preserving 1.5 kHz tone.
    let mut cap_96k = CaptureResampler::new(96_000, 1).unwrap();
    let mono_96k = sine_wave(1_500.0, 0.6, 96_000, 96_000 / 5, 0);
    let mut out_96k = Vec::new();
    cap_96k
        .push_interleaved(&mono_96k, |frame| {
            assert_eq!(frame.len(), INTERNAL_FRAME_SAMPLES_MONO);
            out_96k.extend_from_slice(frame);
        })
        .unwrap();
    let steady_96 = &out_96k[INTERNAL_FRAME_SAMPLES_MONO * 4..];
    assert!(dft_magnitude(steady_96, INTERNAL_SAMPLE_RATE_HZ, 1_500.0) > 0.22);
}

#[test]
fn capture_and_playback_48khz_passthrough_is_exact_unity() {
    let mut cap = CaptureResampler::new(48_000, 1).unwrap();
    let mut pb = PlaybackResampler::new(48_000, 2).unwrap();

    let mono_frame: Vec<f32> = (0..INTERNAL_FRAME_SAMPLES_MONO)
        .map(|i| (i as f32 / INTERNAL_FRAME_SAMPLES_MONO as f32) - 0.5)
        .collect();
    let mut captured = Vec::new();
    cap.push_interleaved(&mono_frame, |f| captured.extend_from_slice(f))
        .unwrap();
    assert_eq!(captured, mono_frame);

    let mut stereo_in = Vec::with_capacity(INTERNAL_FRAME_SAMPLES_MONO * 2);
    for &s in &mono_frame {
        stereo_in.push(s);
        stereo_in.push(-s);
    }
    let mut pb_out = vec![0.0_f32; pb.max_output_samples()];
    let written = pb.process_48khz_stereo(&stereo_in, &mut pb_out).unwrap();
    assert_eq!(written, stereo_in.len());
    assert_eq!(&pb_out[..written], &stereo_in[..]);
}

#[test]
fn playback_resampler_44k1_and_96k_4ch_preserve_signal_and_adapt_channels() {
    for (rate_hz, channels) in [(44_100_u32, 2_u16), (96_000_u32, 4_u16)] {
        let mut pb = PlaybackResampler::new(rate_hz, channels).unwrap();
        let mut scratch = vec![0.0_f32; pb.max_output_samples()];
        let mut left_channel = Vec::new();

        for chunk in 0..20 {
            let mono = sine_wave(
                800.0,
                0.6,
                INTERNAL_SAMPLE_RATE_HZ,
                INTERNAL_FRAME_SAMPLES_MONO,
                chunk * INTERNAL_FRAME_SAMPLES_MONO,
            );
            let mut stereo = Vec::with_capacity(INTERNAL_FRAME_SAMPLES_MONO * 2);
            for s in mono {
                stereo.push(s);
                stereo.push(s);
            }
            let n = pb.process_48khz_stereo(&stereo, &mut scratch).unwrap();
            assert_eq!(n % usize::from(channels), 0);
            for frame in scratch[..n].chunks_exact(usize::from(channels)) {
                left_channel.push(frame[0]);
                if channels == 4 {
                    assert_eq!(frame[2], 0.0);
                    assert_eq!(frame[3], 0.0);
                }
            }
        }

        let tail = &left_channel[left_channel.len() / 2..];
        let rms = rms_energy(tail);
        let mag_800 = dft_magnitude(tail, rate_hz, 800.0);
        assert!(
            rms > 0.3 && mag_800 > 0.22,
            "rate={rate_hz} rms={rms} mag={mag_800}"
        );
    }
}

#[test]
fn spsc_ring_tracks_overruns_underruns_and_concurrent_transfer() {
    let (mut prod, mut cons) = spsc_ring(8).unwrap();
    assert_eq!(prod.capacity(), 8);
    assert_eq!(cons.capacity(), 8);

    // Overrun: push 10 samples into capacity-8 ring -> 8 written, 2 dropped, 1 overrun.
    let data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
    assert_eq!(prod.push_samples_zero_alloc(&data), 8);
    assert_eq!(prod.overrun_count(), 1);
    assert_eq!(prod.dropped_samples(), 2);

    // Underrun via pop_exact leaves output untouched and preserves buffered alignment.
    let mut big = [99.0_f32; 10];
    assert!(!cons.pop_exact(&mut big));
    assert_eq!(cons.underrun_count(), 1);
    assert!(big.iter().all(|&v| v == 99.0));
    assert_eq!(cons.available_samples(), 8);

    // Pop 6, then pop_or_zero 4 -> 2 real + 2 zero-filled, underrun_count increments to 2.
    let mut six = [0.0_f32; 6];
    assert!(cons.pop_exact(&mut six));
    assert_eq!(six, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);

    let mut tail = [9.0_f32; 4];
    assert_eq!(cons.pop_or_zero(&mut tail), 2);
    assert_eq!(tail, [7.0, 8.0, 0.0, 0.0]);
    assert_eq!(cons.underrun_count(), 2);

    // Concurrent single-producer / single-consumer integrity across 10k samples.
    let (mut tx, mut rx) = spsc_ring(256).unwrap();
    let total = 10_000usize;
    let writer = thread::spawn(move || {
        let mut sent = 0usize;
        while sent < total {
            let chunk_end = (sent + 37).min(total);
            let batch: Vec<f32> = (sent..chunk_end).map(|i| i as f32).collect();
            let wrote = tx.push_samples_zero_alloc(&batch);
            sent += wrote;
            if wrote == 0 {
                thread::yield_now();
            }
        }
    });

    let mut received = Vec::with_capacity(total);
    let mut scratch = [0.0_f32; 64];
    while received.len() < total {
        let n = rx.pop_partial(&mut scratch);
        if n > 0 {
            received.extend_from_slice(&scratch[..n]);
        } else {
            thread::yield_now();
        }
    }
    writer.join().unwrap();
    assert_eq!(received.len(), total);
    for (idx, &val) in received.iter().enumerate() {
        assert_eq!(val, idx as f32);
    }
}
