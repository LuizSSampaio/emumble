use std::time::Instant;

use super::{MAX_JITTER_LATENCY_MS, MIN_JITTER_LATENCY_MS};
use crate::voice::opus_codec::{OPUS_SAMPLE_RATE_HZ, SAMPLES_PER_10MS};

/// RFC 3550-style inter-arrival jitter tracker adjusting target latency within `20..=80` ms.
#[derive(Clone, Debug)]
pub(crate) struct AdaptiveJitterTracker {
    baseline_ms: u16,
    effective_ms: u16,
    last_arrival: Option<(u64, Instant)>,
    jitter_estimate_ms: f32,
}

impl AdaptiveJitterTracker {
    pub fn new(baseline_ms: u16) -> Self {
        let clamped = baseline_ms.clamp(MIN_JITTER_LATENCY_MS, MAX_JITTER_LATENCY_MS);
        Self {
            baseline_ms: clamped,
            effective_ms: clamped,
            last_arrival: None,
            jitter_estimate_ms: 0.0,
        }
    }

    pub fn baseline_ms(&self) -> u16 {
        self.baseline_ms
    }

    pub fn effective_ms(&self) -> u16 {
        self.effective_ms
    }

    pub fn set_baseline_ms(&mut self, ms: u16) {
        let clamped = ms.clamp(MIN_JITTER_LATENCY_MS, MAX_JITTER_LATENCY_MS);
        self.baseline_ms = clamped;
        self.effective_ms = clamped;
    }

    pub fn bump_on_late(&mut self) {
        self.effective_ms = (self.effective_ms + 10).min(MAX_JITTER_LATENCY_MS);
    }

    pub fn reset_talkspurt(&mut self) {
        self.last_arrival = None;
    }

    pub fn observe(&mut self, seq: u64, now: Instant) {
        if let Some((prev_seq, prev_at)) = self.last_arrival {
            let seq_delta = (seq.wrapping_sub(prev_seq)) as i64;
            if seq_delta > 0 && seq_delta <= 500 {
                let expected_ms = (seq_delta as f32) * 10.0;
                let actual_ms = now.saturating_duration_since(prev_at).as_secs_f32() * 1000.0;
                let diff = (actual_ms - expected_ms).abs();
                self.jitter_estimate_ms += (diff - self.jitter_estimate_ms) / 16.0;
                let target_f =
                    (f32::from(self.baseline_ms) + self.jitter_estimate_ms * 2.0).round();
                let adaptive = target_f.clamp(
                    f32::from(MIN_JITTER_LATENCY_MS),
                    f32::from(MAX_JITTER_LATENCY_MS),
                ) as u16;
                self.effective_ms = adaptive.clamp(self.baseline_ms, MAX_JITTER_LATENCY_MS);
            }
        }
        self.last_arrival = Some((seq, now));
    }
}

/// Inspects an Opus packet's TOC header without modifying decoder state to return its
/// duration in 10 ms units.
pub(crate) fn infer_frames_10ms(payload: &[u8], default_frame_ms: u16) -> u64 {
    if payload.is_empty() {
        return 0;
    }
    if let Ok(samples) = opus::packet::get_nb_samples(payload, OPUS_SAMPLE_RATE_HZ) {
        return u64::try_from((samples / SAMPLES_PER_10MS).max(1)).unwrap_or(1);
    }
    u64::from((default_frame_ms / 10).max(1))
}
