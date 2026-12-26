//! Push-to-Talk (PTT) transmission gate with deterministic 10 ms release-delay tail.

use crate::traits::{AudioError, INTERNAL_FRAME_MS, validate_hold_ms};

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
    ///
    /// Repeated `true` transitions (e.g., keyboard auto-repeat) are idempotent and do not
    /// re-trigger or disrupt open transmission. Transitioning `true -> false` starts the
    /// configured release-delay countdown on subsequent 10 ms ticks.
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
