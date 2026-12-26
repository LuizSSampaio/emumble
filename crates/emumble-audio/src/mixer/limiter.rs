//! Soft-knee peak limiter and non-finite sample sanitizer for mixed playback PCM.

const DEFAULT_LIMITER_THRESHOLD: f32 = 0.85;
const DEFAULT_LIMITER_CEILING: f32 = 1.0;

/// Soft-knee `tanh` peak limiter keeping mixed output strictly within `[-1.0, 1.0]`.
#[derive(Debug, Clone, Copy)]
pub struct SoftPeakLimiter {
    threshold: f32,
    ceiling: f32,
}

impl Default for SoftPeakLimiter {
    fn default() -> Self {
        Self::new(DEFAULT_LIMITER_THRESHOLD, DEFAULT_LIMITER_CEILING)
    }
}

impl SoftPeakLimiter {
    /// Creates a soft peak limiter with the supplied knee threshold and hard ceiling.
    pub fn new(threshold: f32, ceiling: f32) -> Self {
        let ceiling = if ceiling.is_finite() && ceiling > 0.0 {
            ceiling
        } else {
            DEFAULT_LIMITER_CEILING
        };
        let threshold = if threshold.is_finite() && threshold > 0.0 && threshold < ceiling {
            threshold
        } else {
            ceiling * DEFAULT_LIMITER_THRESHOLD
        };
        Self { threshold, ceiling }
    }

    /// Processes `samples` in place, sanitizing non-finite values and soft-limiting peaks.
    ///
    /// Returns `true` if any sample exceeded the limiter threshold and underwent compression.
    pub fn process_in_place(&self, samples: &mut [f32]) -> bool {
        let headroom = self.ceiling - self.threshold;
        let mut engaged = false;

        for sample in samples {
            if !sample.is_finite() {
                *sample = 0.0;
                continue;
            }
            let abs = sample.abs();
            if abs > self.threshold {
                engaged = true;
                let excess = (abs - self.threshold) / headroom;
                let limited = (self.threshold + headroom * excess.tanh()).min(self.ceiling);
                *sample = limited.copysign(*sample);
            }
        }

        engaged
    }
}
