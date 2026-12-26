//! Sample-rate and channel adapters converting between hardware streams and 48 kHz internal frames.

mod capture;
mod playback;

pub use capture::CaptureResampler;
pub use playback::PlaybackResampler;

use rubato::{SincInterpolationParameters, SincInterpolationType, WindowFunction};

pub(super) const MAX_RELATIVE_RATIO: f64 = 1.05;

pub(super) fn sinc_params() -> SincInterpolationParameters {
    SincInterpolationParameters::new(128, WindowFunction::BlackmanHarris2)
        .oversampling_factor(128)
        .interpolation(SincInterpolationType::Linear)
}

#[inline]
pub(super) fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}
