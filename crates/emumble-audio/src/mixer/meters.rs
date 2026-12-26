//! RMS, peak, dBFS, and per-speaker telemetry calculations.

use emumble_core::ids::UserKey;

use crate::traits::{DEFAULT_GAIN, MixerChannelState};

/// Minimum RMS/peak level required to mark a speaker channel as actively speaking.
pub const SPEAKING_ACTIVITY_THRESHOLD: f32 = 1e-5;
/// Floor dBFS returned for silence.
pub const MIN_DBFS: f32 = -96.0;

/// Computes finite `(rms, peak)` across `samples`, treating non-finite samples as `0.0`.
pub fn compute_rms_peak(samples: &[f32]) -> (f32, f32) {
    if samples.is_empty() {
        return (0.0, 0.0);
    }
    let mut sum_sq = 0.0_f64;
    let mut peak = 0.0_f32;
    for &s in samples {
        let v = if s.is_finite() { s } else { 0.0 };
        let abs = v.abs();
        if abs > peak {
            peak = abs;
        }
        sum_sq += f64::from(v) * f64::from(v);
    }
    let rms = (sum_sq / samples.len() as f64).sqrt() as f32;
    (rms, peak)
}

/// Converts a linear RMS amplitude into decibels full scale clamped to `[-96.0, 0.0]`.
pub fn rms_to_dbfs(rms: f32) -> f32 {
    let safe_rms = if rms.is_finite() { rms.max(1e-6) } else { 1e-6 };
    (20.0 * safe_rms.log10()).clamp(MIN_DBFS, 0.0)
}

#[derive(Debug, Clone)]
pub(crate) struct SpeakerEntry {
    pub user: UserKey,
    pub gain: f32,
    pub muted: bool,
    pub speaking: bool,
    pub rms: f32,
    pub peak: f32,
    pub frame_sum_sq: f64,
    pub frame_samples: usize,
}

impl SpeakerEntry {
    pub fn new(user: UserKey) -> Self {
        Self {
            user,
            gain: DEFAULT_GAIN,
            muted: false,
            speaking: false,
            rms: 0.0,
            peak: 0.0,
            frame_sum_sq: 0.0,
            frame_samples: 0,
        }
    }

    pub fn begin_frame(&mut self) {
        self.speaking = false;
        self.rms = 0.0;
        self.peak = 0.0;
        self.frame_sum_sq = 0.0;
        self.frame_samples = 0;
    }

    pub fn record_sample(&mut self, sample: f32) {
        let abs = sample.abs();
        if abs > self.peak {
            self.peak = abs;
        }
        self.frame_sum_sq += f64::from(sample) * f64::from(sample);
        self.frame_samples += 1;
    }

    pub fn finish_frame(&mut self) {
        if self.frame_samples > 0 {
            self.rms = (self.frame_sum_sq / self.frame_samples as f64).sqrt() as f32;
            self.speaking =
                !self.muted && self.gain > 0.0 && self.rms > SPEAKING_ACTIVITY_THRESHOLD;
        } else {
            self.rms = 0.0;
            self.peak = 0.0;
            self.speaking = false;
        }
    }

    pub fn to_channel_state(&self) -> MixerChannelState {
        MixerChannelState {
            user: self.user.clone(),
            gain: self.gain,
            muted: self.muted,
            speaking: self.speaking,
            rms: self.rms,
            peak: self.peak,
        }
    }
}
