//! Playback sample-rate and channel adapter (48 kHz stereo 10 ms frames -> hardware stream).

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Async, FixedAsync, Resampler};

use super::{MAX_RELATIVE_RATIO, sanitize_sample, sinc_params};
use crate::traits::{
    AudioError, INTERNAL_FRAME_SAMPLES_MONO, INTERNAL_SAMPLE_RATE_HZ, validate_channels,
    validate_sample_rate,
};

const STEREO_10MS_SAMPLES: usize = INTERNAL_FRAME_SAMPLES_MONO * 2;

/// Converts 48 kHz stereo 10 ms (`960`-sample) frames into hardware playback sample rate and channels.
///
/// Pre-allocates internal scratch buffers on construction so steady-state `process_48khz_stereo`
/// performs zero heap allocations.
pub struct PlaybackResampler {
    hw_rate_hz: u32,
    hw_channels: usize,
    resampler: Option<Async<f32>>,
    in_scratch: [f32; STEREO_10MS_SAMPLES],
    stereo_scratch: Vec<f32>,
}

impl PlaybackResampler {
    /// Creates a playback resampler from 48 kHz stereo to `(hw_rate_hz, hw_channels)`.
    pub fn new(hw_rate_hz: u32, hw_channels: u16) -> Result<Self, AudioError> {
        let hw_rate_hz = validate_sample_rate(hw_rate_hz)?;
        let hw_channels = usize::from(validate_channels(hw_channels)?);
        let resampler = if hw_rate_hz == INTERNAL_SAMPLE_RATE_HZ {
            None
        } else {
            let ratio = f64::from(hw_rate_hz) / f64::from(INTERNAL_SAMPLE_RATE_HZ);
            let async_resampler = Async::<f32>::new_sinc(
                ratio,
                MAX_RELATIVE_RATIO,
                &sinc_params(),
                INTERNAL_FRAME_SAMPLES_MONO,
                2,
                FixedAsync::Input,
            )
            .map_err(|err| {
                AudioError::InvalidParameter(format!("failed to build playback resampler: {err}"))
            })?;
            Some(async_resampler)
        };
        let scratch_frames = resampler
            .as_ref()
            .map_or(INTERNAL_FRAME_SAMPLES_MONO, Resampler::output_frames_max);
        Ok(Self {
            hw_rate_hz,
            hw_channels,
            resampler,
            in_scratch: [0.0; STEREO_10MS_SAMPLES],
            stereo_scratch: vec![0.0; scratch_frames * 2],
        })
    }

    /// Returns the configured hardware sample rate in Hz.
    pub const fn hw_rate_hz(&self) -> u32 {
        self.hw_rate_hz
    }

    /// Returns the configured hardware channel count.
    pub const fn hw_channels(&self) -> usize {
        self.hw_channels
    }

    /// Returns the maximum number of interleaved output samples any single 10 ms call can emit.
    pub fn max_output_samples(&self) -> usize {
        let max_frames = self
            .resampler
            .as_ref()
            .map_or(INTERNAL_FRAME_SAMPLES_MONO, Resampler::output_frames_max);
        max_frames * self.hw_channels
    }

    /// Resets internal resampler state.
    pub fn reset(&mut self) {
        if let Some(resampler) = &mut self.resampler {
            resampler.reset();
        }
    }

    /// Resamples one 48 kHz stereo 10 ms frame (`960` interleaved samples) into `out_hw_interleaved`.
    ///
    /// Returns the number of interleaved samples written to `out_hw_interleaved`.
    pub fn process_48khz_stereo(
        &mut self,
        in_48khz_stereo: &[f32],
        out_hw_interleaved: &mut [f32],
    ) -> Result<usize, AudioError> {
        let expected_in = INTERNAL_FRAME_SAMPLES_MONO * 2;
        if in_48khz_stereo.len() != expected_in {
            return Err(AudioError::InvalidParameter(format!(
                "expected {expected_in} interleaved stereo samples, got {}",
                in_48khz_stereo.len()
            )));
        }

        let (stereo_src, frames_out): (&[f32], usize) = match &mut self.resampler {
            None => (in_48khz_stereo, INTERNAL_FRAME_SAMPLES_MONO),
            Some(resampler) => {
                for (dst, &src) in self.in_scratch.iter_mut().zip(in_48khz_stereo.iter()) {
                    *dst = sanitize_sample(src);
                }
                let out_frames = resampler.output_frames_next();
                let input = InterleavedSlice::new(&self.in_scratch, 2, INTERNAL_FRAME_SAMPLES_MONO)
                    .map_err(|err| AudioError::InvalidParameter(err.to_string()))?;
                let mut output = InterleavedSlice::new_mut(&mut self.stereo_scratch, 2, out_frames)
                    .map_err(|err| AudioError::InvalidParameter(err.to_string()))?;
                let (_consumed, produced) = resampler
                    .process_into_buffer(&input, &mut output, None)
                    .map_err(|err| {
                        AudioError::InvalidParameter(format!("playback resample error: {err}"))
                    })?;
                (&self.stereo_scratch[..produced * 2], produced)
            }
        };

        let needed_out = frames_out * self.hw_channels;
        if out_hw_interleaved.len() < needed_out {
            return Err(AudioError::InvalidParameter(format!(
                "playback output slice len {} is smaller than required {needed_out}",
                out_hw_interleaved.len()
            )));
        }

        match self.hw_channels {
            2 => {
                for (dst, &src) in out_hw_interleaved[..needed_out]
                    .iter_mut()
                    .zip(stereo_src[..needed_out].iter())
                {
                    *dst = sanitize_sample(src);
                }
            }
            1 => {
                for i in 0..frames_out {
                    let l = f64::from(sanitize_sample(stereo_src[i * 2]));
                    let r = f64::from(sanitize_sample(stereo_src[i * 2 + 1]));
                    out_hw_interleaved[i] = (0.5 * (l + r)) as f32;
                }
            }
            channels => {
                out_hw_interleaved[..needed_out].fill(0.0);
                for i in 0..frames_out {
                    out_hw_interleaved[i * channels] = sanitize_sample(stereo_src[i * 2]);
                    out_hw_interleaved[i * channels + 1] = sanitize_sample(stereo_src[i * 2 + 1]);
                }
            }
        }
        Ok(needed_out)
    }
}
