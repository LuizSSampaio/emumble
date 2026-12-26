//! Deterministic unit tests for M2 DSP, SPSC ring, resampler, mixer, limiter, VAD, and PTT.

mod gates;
mod mixer_limiter;
mod ring_resample;
mod voice_dsp;

use std::f32::consts::TAU;

use crate::INTERNAL_SAMPLE_RATE_HZ;

pub(super) fn generate_sine(
    freq_hz: f32,
    amplitude: f32,
    sample_rate_hz: u32,
    num_frames: usize,
    phase_offset_samples: usize,
) -> Vec<f32> {
    (0..num_frames)
        .map(|i| {
            let t = (i + phase_offset_samples) as f32 / sample_rate_hz as f32;
            amplitude * (TAU * freq_hz * t).sin()
        })
        .collect()
}

pub(super) fn dft_magnitude_at_hz(samples: &[f32], sample_rate_hz: u32, target_hz: f32) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut re = 0.0_f64;
    let mut im = 0.0_f64;
    let omega = std::f64::consts::TAU * f64::from(target_hz) / f64::from(sample_rate_hz);
    for (n, &x) in samples.iter().enumerate() {
        let angle = omega * (n as f64);
        re += f64::from(x) * angle.cos();
        im -= f64::from(x) * angle.sin();
    }
    ((re * re + im * im).sqrt() / samples.len() as f64) as f32
}

pub(super) fn rms_power(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = if s.is_finite() { f64::from(s) } else { 0.0 };
            v * v
        })
        .sum();
    sum_sq / samples.len() as f64
}

pub(super) fn interleave_stereo_from_mono(mono: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(mono.len() * 2);
    for &s in mono {
        out.push(s);
        out.push(s);
    }
    out
}

pub(super) fn pseudo_noise(len: usize, amplitude: f32, seed: u64) -> Vec<f32> {
    let mut state = seed;
    (0..len)
        .map(|_| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let unit = ((state >> 33) as f32) / (u32::MAX as f32 / 2.0) - 1.0;
            unit * amplitude
        })
        .collect()
}

pub(super) fn speech_like_48k_frame(amplitude: f32, frame_idx: usize) -> Vec<f32> {
    let offset = frame_idx * crate::INTERNAL_FRAME_SAMPLES_MONO;
    (0..crate::INTERNAL_FRAME_SAMPLES_MONO)
        .map(|i| {
            let t = (offset + i) as f32 / INTERNAL_SAMPLE_RATE_HZ as f32;
            let env = 0.6 + 0.4 * (std::f32::consts::TAU * 3.5 * t).sin();
            let tone = 0.55 * (TAU * 310.0 * t).sin()
                + 0.30 * (TAU * 620.0 * t).sin()
                + 0.15 * (TAU * 1250.0 * t).sin();
            amplitude * env * tone
        })
        .collect()
}
