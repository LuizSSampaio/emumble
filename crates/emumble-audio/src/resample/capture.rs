//! Capture sample-rate and channel adapter (hardware stream -> 48 kHz mono 10 ms frames).

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Async, FixedAsync, Resampler};

use super::{MAX_RELATIVE_RATIO, sanitize_sample, sinc_params};
use crate::traits::{
    AudioError, INTERNAL_FRAME_SAMPLES_MONO, INTERNAL_SAMPLE_RATE_HZ, validate_channels,
    validate_sample_rate,
};

const CAPTURE_STAGING_FRAMES: usize = 8_192;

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
                        sanitize_sample(interleaved[offset + i]);
                }
                offset += take_frames;
            } else {
                for i in 0..take_frames {
                    let base = offset + i * self.hw_channels;
                    let mut sum = 0.0_f64;
                    for ch in 0..self.hw_channels {
                        sum += f64::from(sanitize_sample(interleaved[base + ch]));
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
