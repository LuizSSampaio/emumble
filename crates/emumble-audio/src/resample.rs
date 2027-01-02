//! Sample-rate and channel adapters converting between hardware streams and 48 kHz internal frames.

use emumble_core::sanitize_clamped;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

use crate::traits::{
    AudioError, INTERNAL_FRAME_SAMPLES_MONO, INTERNAL_SAMPLE_RATE_HZ, STEREO_10MS_SAMPLES,
    validate_channels, validate_sample_rate,
};

const MAX_RELATIVE_RATIO: f64 = 1.05;
const CAPTURE_STAGING_FRAMES: usize = 8_192;

fn sinc_params() -> SincInterpolationParameters {
    SincInterpolationParameters::new(128, WindowFunction::BlackmanHarris2)
        .oversampling_factor(128)
        .interpolation(SincInterpolationType::Linear)
}

/// Converts arbitrary hardware capture PCM into exact 48 kHz mono 10 ms (`480`-sample) frames.
///
/// Pre-allocates all staging buffers on construction so steady-state `push_interleaved` performs
/// zero heap allocations.
pub struct CaptureResampler {
    hw_rate_hz: u32,
    hw_channels: usize,
    resampler: Option<Async<f32>>,
    mono_staging: Vec<f32>,
    staged_frames: usize,
    frame_out: [f32; INTERNAL_FRAME_SAMPLES_MONO],
}

impl CaptureResampler {
    /// Creates a capture resampler from `(hw_rate_hz, hw_channels)` to 48 kHz mono.
    pub fn new(hw_rate_hz: u32, hw_channels: u16) -> Result<Self, AudioError> {
        let hw_rate_hz = validate_sample_rate(hw_rate_hz)?;
        let hw_channels = usize::from(validate_channels(hw_channels)?);
        let resampler = if hw_rate_hz == INTERNAL_SAMPLE_RATE_HZ {
            None
        } else {
            let ratio = f64::from(INTERNAL_SAMPLE_RATE_HZ) / f64::from(hw_rate_hz);
            let async_resampler = Async::<f32>::new_sinc(
                ratio,
                MAX_RELATIVE_RATIO,
                &sinc_params(),
                INTERNAL_FRAME_SAMPLES_MONO,
                1,
                FixedAsync::Output,
            )
            .map_err(|err| {
                AudioError::InvalidParameter(format!("failed to build capture resampler: {err}"))
            })?;
            Some(async_resampler)
        };
        let min_staging = resampler
            .as_ref()
            .map_or(INTERNAL_FRAME_SAMPLES_MONO * 4, |r| {
                r.input_frames_max().saturating_mul(2)
            });
        let staging_cap = CAPTURE_STAGING_FRAMES.max(min_staging);
        Ok(Self {
            hw_rate_hz,
            hw_channels,
            resampler,
            mono_staging: vec![0.0; staging_cap],
            staged_frames: 0,
            frame_out: [0.0; INTERNAL_FRAME_SAMPLES_MONO],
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

    /// Clears all buffered staging samples and resets internal resampler state.
    pub fn reset(&mut self) {
        self.staged_frames = 0;
        if let Some(resampler) = &mut self.resampler {
            resampler.reset();
        }
    }

    /// Downmixes interleaved hardware samples to mono and emits every complete 48 kHz 10 ms frame.
    ///
    /// Performs zero heap allocations in steady state.
    pub fn push_interleaved<F>(
        &mut self,
        interleaved: &[f32],
        mut on_frame_48k_mono: F,
    ) -> Result<(), AudioError>
    where
        F: FnMut(&[f32]),
    {
        if !interleaved.len().is_multiple_of(self.hw_channels) {
            return Err(AudioError::InvalidParameter(format!(
                "interleaved capture slice length {} is not divisible by {} channels",
                interleaved.len(),
                self.hw_channels
            )));
        }

        let mut offset = 0;
        let inv_channels = 1.0 / (self.hw_channels as f64);

        while offset < interleaved.len() {
            let free_frames = self.mono_staging.len() - self.staged_frames;
            if free_frames == 0 {
                self.drain_frames(&mut on_frame_48k_mono)?;
                continue;
            }
            let remaining_frames = (interleaved.len() - offset) / self.hw_channels;
            let take_frames = remaining_frames.min(free_frames);

            if self.hw_channels == 1 {
                for i in 0..take_frames {
                    self.mono_staging[self.staged_frames + i] =
                        sanitize_clamped(interleaved[offset + i]);
                }
                offset += take_frames;
            } else {
                for i in 0..take_frames {
                    let base = offset + i * self.hw_channels;
                    let mut sum = 0.0_f64;
                    for ch in 0..self.hw_channels {
                        sum += f64::from(sanitize_clamped(interleaved[base + ch]));
                    }
                    self.mono_staging[self.staged_frames + i] = (sum * inv_channels) as f32;
                }
                offset += take_frames * self.hw_channels;
            }

            self.staged_frames += take_frames;
            self.drain_frames(&mut on_frame_48k_mono)?;
        }

        Ok(())
    }

    fn drain_frames<F>(&mut self, on_frame_48k_mono: &mut F) -> Result<(), AudioError>
    where
        F: FnMut(&[f32]),
    {
        loop {
            match &mut self.resampler {
                None => {
                    if self.staged_frames < INTERNAL_FRAME_SAMPLES_MONO {
                        break;
                    }
                    self.frame_out
                        .copy_from_slice(&self.mono_staging[..INTERNAL_FRAME_SAMPLES_MONO]);
                    let remaining = self.staged_frames - INTERNAL_FRAME_SAMPLES_MONO;
                    self.mono_staging
                        .copy_within(INTERNAL_FRAME_SAMPLES_MONO..self.staged_frames, 0);
                    self.staged_frames = remaining;
                    on_frame_48k_mono(&self.frame_out);
                }
                Some(resampler) => {
                    let needed = resampler.input_frames_next();
                    if self.staged_frames < needed {
                        break;
                    }
                    let input = InterleavedSlice::new(&self.mono_staging[..needed], 1, needed)
                        .map_err(|err| AudioError::InvalidParameter(err.to_string()))?;
                    let mut output = InterleavedSlice::new_mut(
                        &mut self.frame_out,
                        1,
                        INTERNAL_FRAME_SAMPLES_MONO,
                    )
                    .map_err(|err| AudioError::InvalidParameter(err.to_string()))?;
                    let (consumed, produced) = resampler
                        .process_into_buffer(&input, &mut output, None)
                        .map_err(|err| {
                            AudioError::InvalidParameter(format!("capture resample error: {err}"))
                        })?;
                    let remaining = self.staged_frames - consumed;
                    self.mono_staging
                        .copy_within(consumed..self.staged_frames, 0);
                    self.staged_frames = remaining;
                    if produced == INTERNAL_FRAME_SAMPLES_MONO {
                        on_frame_48k_mono(&self.frame_out);
                    }
                }
            }
        }
        Ok(())
    }
}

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
        if in_48khz_stereo.len() != STEREO_10MS_SAMPLES {
            return Err(AudioError::InvalidParameter(format!(
                "expected {STEREO_10MS_SAMPLES} interleaved stereo samples, got {}",
                in_48khz_stereo.len()
            )));
        }

        let (stereo_src, frames_out): (&[f32], usize) = match &mut self.resampler {
            None => (in_48khz_stereo, INTERNAL_FRAME_SAMPLES_MONO),
            Some(resampler) => {
                for (dst, &src) in self.in_scratch.iter_mut().zip(in_48khz_stereo.iter()) {
                    *dst = sanitize_clamped(src);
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
                    *dst = sanitize_clamped(src);
                }
            }
            1 => {
                for i in 0..frames_out {
                    let l = f64::from(sanitize_clamped(stereo_src[i * 2]));
                    let r = f64::from(sanitize_clamped(stereo_src[i * 2 + 1]));
                    out_hw_interleaved[i] = (0.5 * (l + r)) as f32;
                }
            }
            channels => {
                out_hw_interleaved[..needed_out].fill(0.0);
                for i in 0..frames_out {
                    out_hw_interleaved[i * channels] = sanitize_clamped(stereo_src[i * 2]);
                    out_hw_interleaved[i * channels + 1] = sanitize_clamped(stereo_src[i * 2 + 1]);
                }
            }
        }
        Ok(needed_out)
    }
}
