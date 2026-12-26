//! Tests for `rubato 5.1` resampling (44.1 kHz mono & 96 kHz 5.1), dynamic rebuild, and silence padding.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use emumble_media::loopback::resampler::LoopbackResampler;
use emumble_media::{
    LOOPBACK_FRAME_SAMPLES_PER_CHANNEL, LiveLoopbackEngine, LoopbackAudioConfig,
    LoopbackCaptureProvider, LoopbackPcmSink, LoopbackSourceInfo, MockLoopbackHal,
    SystemAudioCapture,
};

#[derive(Clone, Debug)]
struct FrameRecord {
    samples: Vec<f32>,
    pts_us: u64,
    is_silence: bool,
}

#[derive(Default)]
struct FrameCollector {
    frames: Mutex<Vec<FrameRecord>>,
}

impl FrameCollector {
    fn snapshot(&self) -> Vec<FrameRecord> {
        self.frames.lock().expect("collector lock").clone()
    }
}

impl LoopbackPcmSink for FrameCollector {
    fn on_loopback_pcm(&self, interleaved_48khz_stereo: &[f32], pts_us: u64, is_silence: bool) {
        self.frames
            .lock()
            .expect("collector lock")
            .push(FrameRecord {
                samples: interleaved_48khz_stereo.to_vec(),
                pts_us,
                is_silence,
            });
    }
}

fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    pred()
}

fn estimate_dominant_frequency_hz(
    mono_samples: &[f32],
    sample_rate_hz: f64,
    candidates: &[f64],
) -> f64 {
    let mut best_freq = candidates[0];
    let mut best_mag = -1.0_f64;
    for &freq in candidates {
        let mut cos_sum = 0.0_f64;
        let mut sin_sum = 0.0_f64;
        let omega = 2.0 * std::f64::consts::PI * freq / sample_rate_hz;
        for (i, &s) in mono_samples.iter().enumerate() {
            let angle = omega * (i as f64);
            cos_sum += f64::from(s) * angle.cos();
            sin_sum += f64::from(s) * angle.sin();
        }
        let mag = cos_sum * cos_sum + sin_sum * sin_sum;
        if mag > best_mag {
            best_mag = mag;
            best_freq = freq;
        }
    }
    best_freq
}

#[test]
fn resampler_44100_mono_and_96000_surround_preserve_signal_and_framing() {
    let mut resampler = LoopbackResampler::new(44_100, 1, 10).unwrap();
    let total_in_44k = 44_100 / 10; // 100 ms
    let mono_44k: Vec<f32> = (0..total_in_44k)
        .map(|i| (2.0 * std::f64::consts::PI * 440.0 * (i as f64) / 44_100.0).sin() as f32 * 0.6)
        .collect();

    let mut out_48k_stereo = Vec::new();
    let mut packet_count = 0usize;
    resampler
        .push_interleaved(&mono_44k, |frame| {
            assert_eq!(frame.len(), LOOPBACK_FRAME_SAMPLES_PER_CHANNEL * 2);
            for lr in frame.as_chunks::<2>().0 {
                assert!((lr[0] - lr[1]).abs() < 1e-5, "mono should duplicate to L/R");
            }
            out_48k_stereo.extend_from_slice(frame);
            packet_count += 1;
        })
        .unwrap();
    assert!(packet_count >= 8);

    let left_ch: Vec<f32> = out_48k_stereo.iter().step_by(2).copied().collect();
    let dominant = estimate_dominant_frequency_hz(&left_ch, 48_000.0, &[220.0, 440.0, 880.0]);
    assert_eq!(dominant, 440.0);

    // Dynamically rebuild for 96 kHz 5.1 (6 ch) -> 48 kHz stereo.
    assert!(resampler.reconfigure(96_000, 6, 10).unwrap());
    assert!(!resampler.reconfigure(96_000, 6, 10).unwrap());

    let total_in_96k = 96_000 / 10; // 100 ms
    let mut surround_96k = Vec::with_capacity(total_in_96k * 6);
    for i in 0..total_in_96k {
        let s = (2.0 * std::f64::consts::PI * 880.0 * (i as f64) / 96_000.0).sin() as f32 * 0.5;
        surround_96k.extend_from_slice(&[s, s, s, 0.0, s, s]);
    }
    let mut out_96_to_48 = Vec::new();
    let mut count_96 = 0usize;
    resampler
        .push_interleaved(&surround_96k, |frame| {
            assert_eq!(frame.len(), LOOPBACK_FRAME_SAMPLES_PER_CHANNEL * 2);
            out_96_to_48.extend_from_slice(frame);
            count_96 += 1;
        })
        .unwrap();
    assert!(count_96 >= 8);

    let left_96: Vec<f32> = out_96_to_48.iter().step_by(2).copied().collect();
    let dominant_96 = estimate_dominant_frequency_hz(&left_96, 48_000.0, &[440.0, 880.0, 1760.0]);
    assert_eq!(dominant_96, 880.0);
}

#[test]
fn mid_session_device_switch_rebuilds_resampler_with_monotonic_pts() {
    let hal = Arc::new(MockLoopbackHal::new());
    let engine = LiveLoopbackEngine::new(Arc::clone(&hal) as _);
    let collector = Arc::new(FrameCollector::default());
    engine.set_pcm_sink(Some(Arc::clone(&collector) as _));
    engine
        .configure_loopback(LoopbackAudioConfig {
            silence_padding: false,
            ..Default::default()
        })
        .unwrap();
    engine.start_loopback(None).unwrap();
    assert_eq!(engine.native_format(), (48_000, 2));
    assert_eq!(engine.resampler_rebuild_count(), 0);

    // Phase 1: 48 kHz stereo.
    assert!(hal.push_sine_wave(48_000, 2, 30, 440.0, 0.4));
    assert!(wait_until(Duration::from_secs(2), || {
        collector.snapshot().len() >= 3
    }));

    // Switch default device to 44.1 kHz mono.
    assert!(hal.simulate_default_device_switch(LoopbackSourceInfo {
        id: "mock-mono-headset".to_owned(),
        name: "Mock Mono Headset".to_owned(),
        is_default: true,
        sample_rate_hz: 44_100,
        channels: 1,
        is_monitor: true,
    }));
    assert!(wait_until(Duration::from_secs(2), || {
        engine.resampler_rebuild_count() >= 1
    }));
    assert_eq!(engine.native_format(), (44_100, 1));
    assert_eq!(
        engine.loopback_status().device_id.as_deref(),
        Some("mock-mono-headset")
    );

    let before_mono = collector.snapshot().len();
    assert!(hal.push_sine_wave(44_100, 1, 80, 440.0, 0.5));
    assert!(wait_until(Duration::from_secs(2), || {
        collector.snapshot().len() >= before_mono + 6
    }));

    // Switch default device to 96 kHz 5.1 surround.
    assert!(hal.simulate_default_device_switch(LoopbackSourceInfo {
        id: "mock-usb-51".to_owned(),
        name: "Mock USB 5.1 DAC".to_owned(),
        is_default: true,
        sample_rate_hz: 96_000,
        channels: 6,
        is_monitor: true,
    }));
    assert!(wait_until(Duration::from_secs(2), || {
        engine.resampler_rebuild_count() >= 2
    }));
    assert_eq!(engine.native_format(), (96_000, 6));

    let before_51 = collector.snapshot().len();
    assert!(hal.push_sine_wave(96_000, 6, 80, 880.0, 0.5));
    assert!(wait_until(Duration::from_secs(2), || {
        collector.snapshot().len() >= before_51 + 6
    }));

    let frames = collector.snapshot();
    for frame in &frames {
        assert_eq!(frame.samples.len(), LOOPBACK_FRAME_SAMPLES_PER_CHANNEL * 2);
    }
    for win in frames.windows(2) {
        assert_eq!(win[1].pts_us, win[0].pts_us + 10_000);
    }

    engine.stop_loopback().unwrap();
}

#[test]
fn silence_padding_emits_zeros_and_increments_counter_on_idle_gaps() {
    let hal = Arc::new(MockLoopbackHal::new());
    let engine = LiveLoopbackEngine::new(Arc::clone(&hal) as _);
    let collector = Arc::new(FrameCollector::default());
    engine.set_pcm_sink(Some(Arc::clone(&collector) as _));

    engine.start_loopback(None).unwrap();

    // Emit nothing from HAL; timer-driven silence padding should advance timestamps & counter.
    assert!(wait_until(Duration::from_secs(2), || {
        engine.loopback_status().silence_frames_emitted >= 3
    }));

    // Explicit OS silent buffer also preserves is_silence and increments counter.
    let before_silence = engine.loopback_status().silence_frames_emitted;
    assert!(hal.simulate_silence_gap(48_000, 2, 20));
    assert!(wait_until(Duration::from_secs(2), || {
        engine.loopback_status().silence_frames_emitted >= before_silence + 2
    }));

    let frames = collector.snapshot();
    assert!(frames.len() >= 5);
    for frame in &frames {
        assert_eq!(frame.samples.len(), LOOPBACK_FRAME_SAMPLES_PER_CHANNEL * 2);
        if frame.is_silence {
            assert!(frame.samples.iter().all(|&s| s == 0.0));
        }
    }
    for win in frames.windows(2) {
        assert_eq!(win[1].pts_us, win[0].pts_us + 10_000);
    }

    let mut ring_out = vec![1.0_f32; LOOPBACK_FRAME_SAMPLES_PER_CHANNEL * 2];
    let pulled = engine.pull_48khz_stereo(&mut ring_out);
    assert_eq!(pulled, LOOPBACK_FRAME_SAMPLES_PER_CHANNEL * 2);
    assert!(ring_out.iter().all(|&s| s == 0.0));

    engine.stop_loopback().unwrap();
}
