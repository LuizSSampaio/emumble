//! Local speaker test-tone auxiliary track for audio preview.

use std::f64::consts::TAU;
use std::sync::Mutex;

use emumble_audio::{AuxiliaryAudioTrack, INTERNAL_SAMPLE_RATE_HZ};

/// Stable engine auxiliary-track ID for the local preview test tone.
pub(crate) const PREVIEW_TONE_TRACK_ID: &str = "audio-preview-tone";
/// Audible preview test-tone frequency in Hz.
pub(crate) const PREVIEW_TONE_FREQ_HZ: f32 = 440.0;
/// Preview test-tone peak amplitude (linear, well below full scale).
pub(crate) const PREVIEW_TONE_AMPLITUDE: f32 = 0.2;

/// Generates a continuous 48 kHz stereo sine tone while audio preview is active.
pub(crate) struct PreviewToneTrack {
    phase: Mutex<f64>,
}

impl PreviewToneTrack {
    pub(crate) fn new() -> Self {
        Self {
            phase: Mutex::new(0.0),
        }
    }
}

impl AuxiliaryAudioTrack for PreviewToneTrack {
    fn track_id(&self) -> &str {
        PREVIEW_TONE_TRACK_ID
    }

    fn gain(&self) -> f32 {
        1.0
    }

    fn is_muted(&self) -> bool {
        false
    }

    fn pull_48khz_stereo(&self, out_interleaved: &mut [f32]) -> usize {
        let frames = out_interleaved.len() / 2;
        if frames == 0 {
            return 0;
        }
        let mut phase = self.phase.lock().unwrap_or_else(|e| e.into_inner());
        let step = TAU * f64::from(PREVIEW_TONE_FREQ_HZ) / f64::from(INTERNAL_SAMPLE_RATE_HZ);
        for pair in out_interleaved[..frames * 2].as_chunks_mut::<2>().0 {
            let sample = ((*phase).sin() as f32) * PREVIEW_TONE_AMPLITUDE;
            pair[0] = sample;
            pair[1] = sample;
            *phase = (*phase + step) % TAU;
        }
        if !out_interleaved.len().is_multiple_of(2) {
            out_interleaved[frames * 2] = 0.0;
        }
        frames * 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_tone_emits_stereo_440hz_sine() {
        let track = PreviewToneTrack::new();
        let mut out = [0.0_f32; 960];
        assert_eq!(track.pull_48khz_stereo(&mut out), 960);

        let peak = out
            .iter()
            .fold(0.0_f32, |max, sample| max.max(sample.abs()));
        assert!(
            (peak - PREVIEW_TONE_AMPLITUDE).abs() < 0.01,
            "unexpected peak {peak}"
        );
        let (pairs, _) = out.as_chunks::<2>();
        let stereo: Vec<f32> = pairs.iter().map(|pair| pair[0]).collect();
        assert!(
            pairs.iter().all(|pair| (pair[0] - pair[1]).abs() < 1e-6),
            "test tone must be identical on both channels"
        );
        let crossings = stereo
            .windows(2)
            .filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0))
            .count();
        assert!(
            (8..=10).contains(&crossings),
            "expected ~8.8 440 Hz zero crossings in 10 ms, got {crossings}"
        );

        let mut next = [0.0_f32; 960];
        assert_eq!(track.pull_48khz_stereo(&mut next), 960);
        assert!(next.iter().any(|sample| sample.abs() > 0.1));
    }
}
