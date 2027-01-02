//! Dynamic `rubato 5.1` resampler and multi-channel (`1..=8` ch) stereo adapter targeting 48 kHz.

use std::f64::consts::FRAC_1_SQRT_2;

use emumble_core::sanitize_clamped;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

use crate::traits::{
    LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, MediaError, validate_loopback_params,
};

const MAX_RELATIVE_RATIO: f64 = 1.05;
const STAGING_MIN_FRAMES: usize = 8_192;
const LFE_WEIGHT: f64 = 0.25;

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
        validate_loopback_params(input_rate_hz, input_channels, frame_duration_ms)?;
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
        validate_loopback_params(input_rate_hz, input_channels, frame_duration_ms)?;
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

/// Mixes one interleaved frame of `1..=8` channels into a stereo `(left, right)` pair.
#[inline]
fn mix_to_stereo(frame: &[f32]) -> (f32, f32) {
    match frame.len() {
        0 => (0.0, 0.0),
        1 => {
            let m = sanitize_clamped(frame[0]);
            (m, m)
        }
        2 => (sanitize_clamped(frame[0]), sanitize_clamped(frame[1])),
        3 => {
            let l = f64::from(sanitize_clamped(frame[0]));
            let r = f64::from(sanitize_clamped(frame[1]));
            let c = f64::from(sanitize_clamped(frame[2])) * FRAC_1_SQRT_2;
            let norm = 1.0 / (1.0 + FRAC_1_SQRT_2);
            (((l + c) * norm) as f32, ((r + c) * norm) as f32)
        }
        4 => {
            let fl = f64::from(sanitize_clamped(frame[0]));
            let fr = f64::from(sanitize_clamped(frame[1]));
            let bl = f64::from(sanitize_clamped(frame[2])) * FRAC_1_SQRT_2;
            let br = f64::from(sanitize_clamped(frame[3])) * FRAC_1_SQRT_2;
            let norm = 1.0 / (1.0 + FRAC_1_SQRT_2);
            (((fl + bl) * norm) as f32, ((fr + br) * norm) as f32)
        }
        5 => {
            let fl = f64::from(sanitize_clamped(frame[0]));
            let fr = f64::from(sanitize_clamped(frame[1]));
            let fc = f64::from(sanitize_clamped(frame[2])) * FRAC_1_SQRT_2;
            let bl = f64::from(sanitize_clamped(frame[3])) * FRAC_1_SQRT_2;
            let br = f64::from(sanitize_clamped(frame[4])) * FRAC_1_SQRT_2;
            let norm = 1.0 / (1.0 + 2.0 * FRAC_1_SQRT_2);
            (
                ((fl + fc + bl) * norm) as f32,
                ((fr + fc + br) * norm) as f32,
            )
        }
        6 => {
            let fl = f64::from(sanitize_clamped(frame[0]));
            let fr = f64::from(sanitize_clamped(frame[1]));
            let fc = f64::from(sanitize_clamped(frame[2])) * FRAC_1_SQRT_2;
            let lfe = f64::from(sanitize_clamped(frame[3])) * LFE_WEIGHT;
            let sl = f64::from(sanitize_clamped(frame[4])) * FRAC_1_SQRT_2;
            let sr = f64::from(sanitize_clamped(frame[5])) * FRAC_1_SQRT_2;
            let norm = 1.0 / (1.0 + 2.0 * FRAC_1_SQRT_2 + LFE_WEIGHT);
            (
                ((fl + fc + lfe + sl) * norm) as f32,
                ((fr + fc + lfe + sr) * norm) as f32,
            )
        }
        8 => {
            let fl = f64::from(sanitize_clamped(frame[0]));
            let fr = f64::from(sanitize_clamped(frame[1]));
            let fc = f64::from(sanitize_clamped(frame[2])) * FRAC_1_SQRT_2;
            let lfe = f64::from(sanitize_clamped(frame[3])) * LFE_WEIGHT;
            let bl = f64::from(sanitize_clamped(frame[4])) * FRAC_1_SQRT_2;
            let br = f64::from(sanitize_clamped(frame[5])) * FRAC_1_SQRT_2;
            let sl = f64::from(sanitize_clamped(frame[6])) * FRAC_1_SQRT_2;
            let sr = f64::from(sanitize_clamped(frame[7])) * FRAC_1_SQRT_2;
            let norm = 1.0 / (1.0 + 3.0 * FRAC_1_SQRT_2 + LFE_WEIGHT);
            (
                ((fl + fc + lfe + bl + sl) * norm) as f32,
                ((fr + fc + lfe + br + sr) * norm) as f32,
            )
        }
        _ => {
            let fl = f64::from(sanitize_clamped(frame[0]));
            let fr = f64::from(sanitize_clamped(frame[1]));
            let fc = f64::from(sanitize_clamped(frame[2])) * FRAC_1_SQRT_2;
            let lfe = f64::from(sanitize_clamped(frame[3])) * LFE_WEIGHT;
            let mut l_sum = fl + fc + lfe;
            let mut r_sum = fr + fc + lfe;
            let mut l_w = 1.0 + FRAC_1_SQRT_2 + LFE_WEIGHT;
            let mut r_w = l_w;
            for (idx, &sample) in frame.iter().enumerate().skip(4) {
                let s = f64::from(sanitize_clamped(sample)) * FRAC_1_SQRT_2;
                if idx % 2 == 0 {
                    l_sum += s;
                    l_w += FRAC_1_SQRT_2;
                } else {
                    r_sum += s;
                    r_w += FRAC_1_SQRT_2;
                }
            }
            ((l_sum / l_w) as f32, (r_sum / r_w) as f32)
        }
    }
}
