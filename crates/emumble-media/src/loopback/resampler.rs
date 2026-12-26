//! Dynamic `rubato 5.1` resampler and multi-channel adapter targeting 48 kHz stereo `f32`.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

use super::channel_mix::mix_to_stereo;
use crate::traits::{
    LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, MAX_LOOPBACK_CHANNELS, MAX_LOOPBACK_FRAME_MS,
    MAX_LOOPBACK_SAMPLE_RATE_HZ, MIN_LOOPBACK_FRAME_MS, MIN_LOOPBACK_SAMPLE_RATE_HZ, MediaError,
};

const MAX_RELATIVE_RATIO: f64 = 1.05;
const STAGING_MIN_FRAMES: usize = 8_192;

fn sinc_params() -> SincInterpolationParameters {
    SincInterpolationParameters::new(128, WindowFunction::BlackmanHarris2)
        .oversampling_factor(128)
        .interpolation(SincInterpolationType::Linear)
}

/// Converts arbitrary-rate, arbitrary-channel interleaved PCM into fixed 48 kHz stereo frames.
pub struct LoopbackResampler {
    input_rate_hz: u32,
    input_channels: u16,
    frame_duration_ms: u32,
    out_frames_per_packet: usize,
    resampler: Option<Async<f32>>,
    stereo_staging: Vec<f32>,
    staged_frames: usize,
    frame_out: Vec<f32>,
}

impl LoopbackResampler {
    /// Builds a resampler converting `(input_rate_hz, input_channels)` to 48 kHz stereo frames
    /// sized by `frame_duration_ms`.
    pub fn new(
        input_rate_hz: u32,
        input_channels: u16,
        frame_duration_ms: u32,
    ) -> Result<Self, MediaError> {
        validate_resampler_params(input_rate_hz, input_channels, frame_duration_ms)?;
        let out_frames_per_packet = output_frames_for_duration(frame_duration_ms);
        let resampler = build_async_resampler(input_rate_hz, out_frames_per_packet)?;
        let staging_frames = staging_capacity(resampler.as_ref(), out_frames_per_packet);
        Ok(Self {
            input_rate_hz,
            input_channels,
            frame_duration_ms,
            out_frames_per_packet,
            resampler,
            stereo_staging: vec![0.0; staging_frames * usize::from(LOOPBACK_CHANNELS)],
            staged_frames: 0,
            frame_out: vec![0.0; out_frames_per_packet * usize::from(LOOPBACK_CHANNELS)],
        })
    }

    /// Rebuilds the internal `rubato::Async<f32>` resampler and staging state if parameters changed.
    ///
    /// Returns `Ok(true)` when a rebuild occurred and `Ok(false)` when parameters were unchanged.
    pub fn reconfigure(
        &mut self,
        input_rate_hz: u32,
        input_channels: u16,
        frame_duration_ms: u32,
    ) -> Result<bool, MediaError> {
        validate_resampler_params(input_rate_hz, input_channels, frame_duration_ms)?;
        if self.input_rate_hz == input_rate_hz
            && self.input_channels == input_channels
            && self.frame_duration_ms == frame_duration_ms
        {
            return Ok(false);
        }

        let out_frames_per_packet = output_frames_for_duration(frame_duration_ms);
        let resampler = build_async_resampler(input_rate_hz, out_frames_per_packet)?;
        let staging_frames = staging_capacity(resampler.as_ref(), out_frames_per_packet);

        self.input_rate_hz = input_rate_hz;
        self.input_channels = input_channels;
        self.frame_duration_ms = frame_duration_ms;
        self.out_frames_per_packet = out_frames_per_packet;
        self.resampler = resampler;
        self.stereo_staging
            .resize(staging_frames * usize::from(LOOPBACK_CHANNELS), 0.0);
        self.staged_frames = 0;
        self.frame_out
            .resize(out_frames_per_packet * usize::from(LOOPBACK_CHANNELS), 0.0);
        Ok(true)
    }

    /// Returns the configured native input sample rate in Hz.
    pub const fn input_rate_hz(&self) -> u32 {
        self.input_rate_hz
    }

    /// Returns the configured native input channel count.
    pub const fn input_channels(&self) -> u16 {
        self.input_channels
    }

    /// Returns the output frame length per emitted 48 kHz packet (in samples per channel).
    pub const fn out_frames_per_packet(&self) -> usize {
        self.out_frames_per_packet
    }

    /// Downmixes/upmixes `interleaved` samples to stereo, resamples to 48 kHz, and invokes
    /// `on_frame` for each complete 48 kHz stereo `frame_duration_ms` packet.
    pub fn push_interleaved<F>(
        &mut self,
        interleaved: &[f32],
        mut on_frame: F,
    ) -> Result<(), MediaError>
    where
        F: FnMut(&[f32]),
    {
        let in_ch = usize::from(self.input_channels);
        if !interleaved.len().is_multiple_of(in_ch) {
            return Err(MediaError::InvalidParameter(format!(
                "interleaved loopback slice length {} is not divisible by {in_ch} channels",
                interleaved.len()
            )));
        }

        let staging_frame_cap = self.stereo_staging.len() / usize::from(LOOPBACK_CHANNELS);
        let mut offset = 0;
        while offset < interleaved.len() {
            let free_frames = staging_frame_cap - self.staged_frames;
            if free_frames == 0 {
                self.drain_frames(&mut on_frame)?;
                continue;
            }
            let remaining_frames = (interleaved.len() - offset) / in_ch;
            let take_frames = remaining_frames.min(free_frames);

            for i in 0..take_frames {
                let src = &interleaved[offset + i * in_ch..offset + (i + 1) * in_ch];
                let (l, r) = mix_to_stereo(src);
                let dst_idx = (self.staged_frames + i) * 2;
                self.stereo_staging[dst_idx] = l;
                self.stereo_staging[dst_idx + 1] = r;
            }
            offset += take_frames * in_ch;
            self.staged_frames += take_frames;
            self.drain_frames(&mut on_frame)?;
        }

        Ok(())
    }

    fn drain_frames<F>(&mut self, on_frame: &mut F) -> Result<(), MediaError>
    where
        F: FnMut(&[f32]),
    {
        let ch = usize::from(LOOPBACK_CHANNELS);
        loop {
            match &mut self.resampler {
                None => {
                    if self.staged_frames < self.out_frames_per_packet {
                        break;
                    }
                    let packet_samples = self.out_frames_per_packet * ch;
                    self.frame_out[..packet_samples]
                        .copy_from_slice(&self.stereo_staging[..packet_samples]);
                    let total_samples = self.staged_frames * ch;
                    self.stereo_staging
                        .copy_within(packet_samples..total_samples, 0);
                    self.staged_frames -= self.out_frames_per_packet;
                    on_frame(&self.frame_out[..packet_samples]);
                }
                Some(resampler) => {
                    let needed = resampler.input_frames_next();
                    if self.staged_frames < needed {
                        break;
                    }
                    let needed_samples = needed * ch;
                    let input =
                        InterleavedSlice::new(&self.stereo_staging[..needed_samples], ch, needed)
                            .map_err(|err| MediaError::InvalidParameter(err.to_string()))?;
                    let mut output = InterleavedSlice::new_mut(
                        &mut self.frame_out,
                        ch,
                        self.out_frames_per_packet,
                    )
                    .map_err(|err| MediaError::InvalidParameter(err.to_string()))?;
                    let (consumed, produced) = resampler
                        .process_into_buffer(&input, &mut output, None)
                        .map_err(|err| {
                            MediaError::InvalidParameter(format!("loopback resample error: {err}"))
                        })?;
                    let consumed_samples = consumed * ch;
                    let total_samples = self.staged_frames * ch;
                    self.stereo_staging
                        .copy_within(consumed_samples..total_samples, 0);
                    self.staged_frames -= consumed;
                    if produced == self.out_frames_per_packet {
                        on_frame(&self.frame_out[..produced * ch]);
                    }
                }
            }
        }
        Ok(())
    }
}

fn validate_resampler_params(
    input_rate_hz: u32,
    input_channels: u16,
    frame_duration_ms: u32,
) -> Result<(), MediaError> {
    if !(MIN_LOOPBACK_SAMPLE_RATE_HZ..=MAX_LOOPBACK_SAMPLE_RATE_HZ).contains(&input_rate_hz) {
        return Err(MediaError::InvalidParameter(format!(
            "loopback sample_rate_hz {input_rate_hz} must be within {MIN_LOOPBACK_SAMPLE_RATE_HZ}..={MAX_LOOPBACK_SAMPLE_RATE_HZ}"
        )));
    }
    if input_channels == 0 || input_channels > MAX_LOOPBACK_CHANNELS {
        return Err(MediaError::InvalidParameter(format!(
            "loopback channels {input_channels} must be within 1..={MAX_LOOPBACK_CHANNELS}"
        )));
    }
    if !(MIN_LOOPBACK_FRAME_MS..=MAX_LOOPBACK_FRAME_MS).contains(&frame_duration_ms) {
        return Err(MediaError::InvalidParameter(format!(
            "loopback frame_duration_ms {frame_duration_ms} must be within {MIN_LOOPBACK_FRAME_MS}..={MAX_LOOPBACK_FRAME_MS}"
        )));
    }
    Ok(())
}

const fn output_frames_for_duration(frame_duration_ms: u32) -> usize {
    ((LOOPBACK_SAMPLE_RATE_HZ as usize) * (frame_duration_ms as usize)) / 1000
}

fn build_async_resampler(
    input_rate_hz: u32,
    out_frames: usize,
) -> Result<Option<Async<f32>>, MediaError> {
    if input_rate_hz == LOOPBACK_SAMPLE_RATE_HZ {
        return Ok(None);
    }
    let ratio = f64::from(LOOPBACK_SAMPLE_RATE_HZ) / f64::from(input_rate_hz);
    let async_resampler = Async::<f32>::new_sinc(
        ratio,
        MAX_RELATIVE_RATIO,
        &sinc_params(),
        out_frames,
        usize::from(LOOPBACK_CHANNELS),
        FixedAsync::Output,
    )
    .map_err(|err| {
        MediaError::InvalidParameter(format!("failed to build loopback resampler: {err}"))
    })?;
    Ok(Some(async_resampler))
}

fn staging_capacity(resampler: Option<&Async<f32>>, out_frames: usize) -> usize {
    let min_req = resampler.map_or(out_frames * 4, |r| r.input_frames_max().saturating_mul(2));
    STAGING_MIN_FRAMES.max(min_req)
}
