//! Voice transmission gates: Push-to-Talk (PTT), Voice Activity (VAD), and combined gate.

use crate::mixer::{MIN_DBFS, compute_rms_peak, rms_to_dbfs};
use crate::traits::{
    AudioDspParams, AudioError, AudioTransmissionMode, INTERNAL_FRAME_MS, validate_hold_ms,
    validate_vad_threshold_db,
};

/// Deterministic 10 ms frame-stepped Push-to-Talk gate with configurable release tail.
#[derive(Debug, Clone)]
pub struct PttGate {
    key_held: bool,
    release_delay_ms: u32,
    tail_frames_total: u32,
    tail_remaining_frames: u32,
}

impl Default for PttGate {
    fn default() -> Self {
        Self {
            key_held: false,
            release_delay_ms: 150,
            tail_frames_total: 15,
            tail_remaining_frames: 0,
        }
    }
}

impl PttGate {
    /// Creates a PTT gate with the given release tail duration in milliseconds.
    pub fn new(release_delay_ms: u32) -> Result<Self, AudioError> {
        let release_delay_ms = validate_hold_ms(release_delay_ms)?;
        Ok(Self {
            key_held: false,
            release_delay_ms,
            tail_frames_total: release_delay_ms.div_ceil(INTERNAL_FRAME_MS),
            tail_remaining_frames: 0,
        })
    }

    /// Updates the release-delay tail duration in milliseconds (`0..=5000`).
    pub fn set_release_delay_ms(&mut self, release_delay_ms: u32) -> Result<(), AudioError> {
        let release_delay_ms = validate_hold_ms(release_delay_ms)?;
        self.release_delay_ms = release_delay_ms;
        self.tail_frames_total = release_delay_ms.div_ceil(INTERNAL_FRAME_MS);
        if self.key_held {
            self.tail_remaining_frames = self.tail_frames_total;
        } else {
            self.tail_remaining_frames = self.tail_remaining_frames.min(self.tail_frames_total);
        }
        Ok(())
    }

    /// Returns the configured release-delay tail duration in milliseconds.
    pub const fn release_delay_ms(&self) -> u32 {
        self.release_delay_ms
    }

    /// Updates the current physical key hold state idempotently.
    pub fn set_key_held(&mut self, held: bool) {
        if held {
            self.key_held = true;
            self.tail_remaining_frames = self.tail_frames_total;
        } else {
            self.key_held = false;
        }
    }

    /// Updates key hold state and advances the gate by one 10 ms frame, returning whether TX is open.
    pub fn step_10ms(&mut self, key_held: bool) -> bool {
        self.set_key_held(key_held);
        self.tick_10ms()
    }

    /// Advances the gate by one 10 ms frame using the current `key_held` state.
    pub fn tick_10ms(&mut self) -> bool {
        if self.key_held {
            self.tail_remaining_frames = self.tail_frames_total;
            return true;
        }
        if self.tail_remaining_frames > 0 {
            self.tail_remaining_frames -= 1;
            return true;
        }
        false
    }

    /// Returns whether the PTT key is currently held.
    pub const fn is_key_held(&self) -> bool {
        self.key_held
    }

    /// Returns whether the PTT gate is currently open (held or in release tail).
    pub const fn is_transmitting(&self) -> bool {
        self.key_held || self.tail_remaining_frames > 0
    }

    /// Returns the number of 10 ms release-tail frames still remaining.
    pub const fn tail_remaining_frames(&self) -> u32 {
        self.tail_remaining_frames
    }

    /// Resets held state and clears any active release tail.
    pub fn reset(&mut self) {
        self.key_held = false;
        self.tail_remaining_frames = 0;
    }
}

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

/// Snapshot produced by [`TransmissionGate`] for each 10 ms capture quantum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransmissionGateStatus {
    pub transmitting: bool,
    pub vad_open: bool,
    pub ptt_active: bool,
    pub input_dbfs: f32,
}

impl Default for TransmissionGateStatus {
    fn default() -> Self {
        Self {
            transmitting: false,
            vad_open: false,
            ptt_active: false,
            input_dbfs: MIN_DBFS,
        }
    }
}

/// Combined Continuous / VAD / PTT transmission gate respecting local mute and deafen flags.
#[derive(Debug, Clone, Default)]
pub struct TransmissionGate {
    pub mode: AudioTransmissionMode,
    pub ptt: PttGate,
    pub vad: VadGate,
    pub self_muted: bool,
    pub self_deafened: bool,
}

impl TransmissionGate {
    /// Applies updated DSP parameters to the gate without dropping active hold/tail state.
    pub fn apply_params(&mut self, params: &AudioDspParams) -> Result<(), AudioError> {
        params.validate()?;
        self.mode = params.transmission_mode;
        self.ptt.set_release_delay_ms(params.ptt_release_delay_ms)?;
        self.vad.configure(
            params.vad_threshold_db,
            params.vad_attack_ms,
            params.vad_hold_ms,
        )
    }

    /// Steps the transmission gate by one 10 ms frame and returns gating + level telemetry.
    pub fn evaluate_10ms(&mut self, post_dsp_mono: &[f32]) -> TransmissionGateStatus {
        let ptt_active = self.ptt.tick_10ms();
        let vad_open = self.vad.process_frame(post_dsp_mono);
        let raw_open = match self.mode {
            AudioTransmissionMode::Continuous => true,
            AudioTransmissionMode::PushToTalk => ptt_active,
            AudioTransmissionMode::VoiceActivity => vad_open,
        };
        let transmitting = raw_open && !self.self_muted && !self.self_deafened;
        TransmissionGateStatus {
            transmitting,
            vad_open,
            ptt_active,
            input_dbfs: self.vad.last_dbfs(),
        }
    }
}
