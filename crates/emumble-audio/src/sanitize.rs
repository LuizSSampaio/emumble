//! Shared finite-sample sanitization for real-time audio DSP and mixing.

#[inline]
pub(crate) fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}
