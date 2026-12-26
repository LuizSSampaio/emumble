//! Shared black-box fixtures and deterministic signal helpers for Phase 3 acceptance tests.

use std::f32::consts::TAU;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use emumble_audio::{
    AudioEngineHealth, AudioMeterSnapshot, AudioMixerSnapshot, AudioTelemetryListener,
    AuxiliaryAudioTrack, INTERNAL_FRAME_SAMPLES_MONO, INTERNAL_SAMPLE_RATE_HZ, VoiceCaptureSink,
};
use emumble_core::error::EmumbleError;

pub fn sine_wave(
    freq_hz: f32,
    amplitude: f32,
    sample_rate_hz: u32,
    frames: usize,
    offset_frames: usize,
) -> Vec<f32> {
    (0..frames)
        .map(|i| {
            let t = (i + offset_frames) as f32 / sample_rate_hz as f32;
            amplitude * (TAU * freq_hz * t).sin()
        })
        .collect()
}

pub fn speech_like_frame(amplitude: f32, frame_idx: usize) -> Vec<f32> {
    let offset = frame_idx * INTERNAL_FRAME_SAMPLES_MONO;
    (0..INTERNAL_FRAME_SAMPLES_MONO)
        .map(|i| {
            let t = (offset + i) as f32 / INTERNAL_SAMPLE_RATE_HZ as f32;
            let env = 0.65 + 0.35 * (TAU * 3.2 * t).sin();
            let harm = 0.55 * (TAU * 280.0 * t).sin()
                + 0.30 * (TAU * 560.0 * t).sin()
                + 0.15 * (TAU * 1120.0 * t).sin();
            amplitude * env * harm
        })
        .collect()
}

pub fn pseudo_noise(len: usize, amplitude: f32, seed: u64) -> Vec<f32> {
    let mut state = seed;
    (0..len)
        .map(|_| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let unit = ((state >> 33) as f32) / (u32::MAX as f32 / 2.0) - 1.0;
            unit * amplitude
        })
        .collect()
}

pub fn dft_magnitude(samples: &[f32], sample_rate_hz: u32, target_hz: f32) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let omega = std::f64::consts::TAU * f64::from(target_hz) / f64::from(sample_rate_hz);
    let (mut re, mut im) = (0.0_f64, 0.0_f64);
    for (idx, &s) in samples.iter().enumerate() {
        let angle = omega * (idx as f64);
        re += f64::from(s) * angle.cos();
        im -= f64::from(s) * angle.sin();
    }
    ((re * re + im * im).sqrt() / samples.len() as f64) as f32
}

pub fn rms_energy(samples: &[f32]) -> f32 {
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
    (sum_sq / samples.len() as f64).sqrt() as f32
}

pub struct RecordingSink {
    frames: Mutex<Vec<(Vec<f32>, bool)>>,
}

impl RecordingSink {
    pub fn new() -> Self {
        Self {
            frames: Mutex::new(Vec::new()),
        }
    }

    pub fn take(&self) -> Vec<(Vec<f32>, bool)> {
        std::mem::take(&mut self.frames.lock().expect("sink lock"))
    }

    pub fn recent_tail(&self, count: usize) -> Vec<(Vec<f32>, bool)> {
        let guard = self.frames.lock().expect("sink lock");
        let start = guard.len().saturating_sub(count);
        guard[start..].to_vec()
    }
}

impl VoiceCaptureSink for RecordingSink {
    fn push_capture_frame(
        &self,
        pcm_48khz_mono: &[f32],
        transmitting: bool,
    ) -> Result<(), EmumbleError> {
        self.frames
            .lock()
            .expect("sink lock")
            .push((pcm_48khz_mono.to_vec(), transmitting));
        Ok(())
    }
}

pub struct ConstantAuxTrack {
    id: &'static str,
    level: f32,
    gain: f32,
    muted: AtomicBool,
}

impl ConstantAuxTrack {
    pub fn new(id: &'static str, level: f32, gain: f32) -> Self {
        Self {
            id,
            level,
            gain,
            muted: AtomicBool::new(false),
        }
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Release);
    }
}

impl AuxiliaryAudioTrack for ConstantAuxTrack {
    fn track_id(&self) -> &str {
        self.id
    }

    fn gain(&self) -> f32 {
        self.gain
    }

    fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Acquire)
    }

    fn pull_48khz_stereo(&self, out_interleaved: &mut [f32]) -> usize {
        out_interleaved.fill(self.level);
        out_interleaved.len()
    }
}

#[derive(Default)]
pub struct TelemetryRecorder {
    pub meters: Mutex<Vec<AudioMeterSnapshot>>,
    pub mixers: Mutex<Vec<AudioMixerSnapshot>>,
    pub health: Mutex<Vec<AudioEngineHealth>>,
    pub meter_events: AtomicUsize,
}

impl AudioTelemetryListener for TelemetryRecorder {
    fn on_meter(&self, meter: AudioMeterSnapshot) {
        self.meter_events.fetch_add(1, Ordering::Relaxed);
        self.meters.lock().expect("meters").push(meter);
    }

    fn on_mixer(&self, mixer: AudioMixerSnapshot) {
        self.mixers.lock().expect("mixers").push(mixer);
    }

    fn on_health(&self, status: AudioEngineHealth) {
        self.health.lock().expect("health").push(status);
    }
}

pub fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    pred()
}
