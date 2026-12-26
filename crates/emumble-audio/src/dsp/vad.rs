//! Voice Activity Detection (VAD) gate with attack grace and hold-tail timing.

use crate::mixer::meters::{MIN_DBFS, compute_rms_peak, rms_to_dbfs};
use crate::traits::{
    AudioDspParams, AudioError, INTERNAL_FRAME_MS, validate_hold_ms, validate_vad_threshold_db,
};

fn attack_frames(attack_ms: u32) -> u32 {
    if attack_ms == 0 {
        1
    } else {
        attack_ms.div_ceil(INTERNAL_FRAME_MS)
    }
}

/// Frame-stepped 10 ms Voice Activity Detection gate with attack transient rejection and hold tail.
#[derive(Debug, Clone)]
pub struct VadGate {
    threshold_db: f32,
    attack_ms: u32,
    hold_ms: u32,
    attack_frames_required: u32,
    hold_frames_total: u32,
    consecutive_above: u32,
    hold_remaining_frames: u32,
    open: bool,
    last_dbfs: f32,
}

impl Default for VadGate {
    fn default() -> Self {
        Self {
            threshold_db: -40.0,
            attack_ms: AudioDspParams::DEFAULT_VAD_ATTACK_MS,
            hold_ms: 250,
            attack_frames_required: attack_frames(AudioDspParams::DEFAULT_VAD_ATTACK_MS),
            hold_frames_total: 25,
            consecutive_above: 0,
            hold_remaining_frames: 0,
            open: false,
            last_dbfs: MIN_DBFS,
        }
    }
}

impl VadGate {
    /// Creates a VAD gate with threshold (dBFS), attack duration (ms), and hold duration (ms).
    pub fn new(threshold_db: f32, attack_ms: u32, hold_ms: u32) -> Result<Self, AudioError> {
        let mut gate = Self::default();
        gate.configure(threshold_db, attack_ms, hold_ms)?;
        Ok(gate)
    }

    /// Updates threshold, attack, and hold parameters without resetting an already-open gate.
    pub fn configure(
        &mut self,
        threshold_db: f32,
        attack_ms: u32,
        hold_ms: u32,
    ) -> Result<(), AudioError> {
        let threshold_db = validate_vad_threshold_db(threshold_db)?;
        let attack_ms = AudioDspParams::validate_vad_attack_ms(attack_ms)?;
        let hold_ms = validate_hold_ms(hold_ms)?;

        self.threshold_db = threshold_db;
        self.attack_ms = attack_ms;
        self.hold_ms = hold_ms;
        self.attack_frames_required = attack_frames(attack_ms);
        self.hold_frames_total = hold_ms.div_ceil(INTERNAL_FRAME_MS);
        self.hold_remaining_frames = self.hold_remaining_frames.min(self.hold_frames_total);
        Ok(())
    }

    /// Evaluates one 10 ms mono PCM frame and returns whether the VAD gate is open.
    pub fn process_frame(&mut self, mono_samples: &[f32]) -> bool {
        let (rms, _) = compute_rms_peak(mono_samples);
        let dbfs = rms_to_dbfs(rms);
        self.last_dbfs = dbfs;

        if dbfs >= self.threshold_db {
            self.consecutive_above = self.consecutive_above.saturating_add(1);
            if self.open || self.consecutive_above >= self.attack_frames_required {
                self.open = true;
                self.hold_remaining_frames = self.hold_frames_total;
            }
        } else {
            self.consecutive_above = 0;
            if self.open {
                if self.hold_remaining_frames > 0 {
                    self.hold_remaining_frames -= 1;
                } else {
                    self.open = false;
                }
            }
        }

        self.open
    }

    /// Returns whether the VAD gate is currently open.
    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// Returns the most recently measured input frame level in dBFS.
    pub const fn last_dbfs(&self) -> f32 {
        self.last_dbfs
    }

    /// Returns normalized attack progress in `0.0..=1.0` (`1.0` when open).
    pub fn attack_progress(&self) -> f32 {
        if self.open {
            1.0
        } else {
            (self.consecutive_above as f32 / self.attack_frames_required.max(1) as f32).min(1.0)
        }
    }

    /// Returns the configured threshold in dBFS.
    pub const fn threshold_db(&self) -> f32 {
        self.threshold_db
    }

    /// Resets gate state and clears any active attack or hold counters.
    pub fn reset(&mut self) {
        self.consecutive_above = 0;
        self.hold_remaining_frames = 0;
        self.open = false;
        self.last_dbfs = MIN_DBFS;
    }
}
