//! Multi-speaker 48 kHz live audio mixer with per-user gain/mute, meters, and soft limiting.

use std::sync::Arc;

use emumble_core::ids::UserKey;
use emumble_core::sanitize_sample;

use crate::ports::{AuxiliaryAudioTrack, SpeakerAudioFrame};
pub use crate::traits::STEREO_10MS_SAMPLES;
use crate::traits::{
    AudioError, AudioMixerSnapshot, DEFAULT_GAIN, INTERNAL_FRAME_SAMPLES_MONO,
    MIN_VAD_THRESHOLD_DB, MixerChannelState, validate_gain,
};

const DEFAULT_LIMITER_THRESHOLD: f32 = 0.85;
const DEFAULT_LIMITER_CEILING: f32 = 1.0;

/// Minimum RMS/peak level required to mark a speaker channel as actively speaking.
pub const SPEAKING_ACTIVITY_THRESHOLD: f32 = 1e-5;
/// Floor dBFS returned for silence (shared with `MIN_VAD_THRESHOLD_DB`).
pub const MIN_DBFS: f32 = MIN_VAD_THRESHOLD_DB;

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

/// Computes finite `(rms, peak)` across `samples`, treating non-finite samples as `0.0`.
pub fn compute_rms_peak(samples: &[f32]) -> (f32, f32) {
    if samples.is_empty() {
        return (0.0, 0.0);
    }
    let mut sum_sq = 0.0_f64;
    let mut peak = 0.0_f32;
    for &s in samples {
        let v = sanitize_sample(s);
        let abs = v.abs();
        if abs > peak {
            peak = abs;
        }
        sum_sq += f64::from(v) * f64::from(v);
    }
    let rms = (sum_sq / samples.len() as f64).sqrt() as f32;
    (rms, peak)
}

/// Converts a linear RMS amplitude into decibels full scale clamped to `[-96.0, 0.0]`.
pub fn rms_to_dbfs(rms: f32) -> f32 {
    let safe_rms = if rms.is_finite() { rms.max(1e-6) } else { 1e-6 };
    (20.0 * safe_rms.log10()).clamp(MIN_DBFS, 0.0)
}

#[derive(Debug, Clone)]
struct SpeakerEntry {
    user: UserKey,
    gain: f32,
    muted: bool,
    speaking: bool,
    rms: f32,
    peak: f32,
    frame_sum_sq: f64,
    frame_samples: usize,
}

impl SpeakerEntry {
    fn new(user: UserKey) -> Self {
        Self {
            user,
            gain: DEFAULT_GAIN,
            muted: false,
            speaking: false,
            rms: 0.0,
            peak: 0.0,
            frame_sum_sq: 0.0,
            frame_samples: 0,
        }
    }

    fn begin_frame(&mut self) {
        self.speaking = false;
        self.rms = 0.0;
        self.peak = 0.0;
        self.frame_sum_sq = 0.0;
        self.frame_samples = 0;
    }

    fn record_sample(&mut self, sample: f32) {
        let abs = sample.abs();
        if abs > self.peak {
            self.peak = abs;
        }
        self.frame_sum_sq += f64::from(sample) * f64::from(sample);
        self.frame_samples += 1;
    }

    fn finish_frame(&mut self) {
        if self.frame_samples > 0 {
            self.rms = (self.frame_sum_sq / self.frame_samples as f64).sqrt() as f32;
            self.speaking =
                !self.muted && self.gain > 0.0 && self.rms > SPEAKING_ACTIVITY_THRESHOLD;
        } else {
            self.rms = 0.0;
            self.peak = 0.0;
            self.speaking = false;
        }
    }

    fn to_channel_state(&self) -> MixerChannelState {
        MixerChannelState {
            user: self.user.clone(),
            gain: self.gain,
            muted: self.muted,
            speaking: self.speaking,
            rms: self.rms,
            peak: self.peak,
        }
    }
}

/// Real-time 48 kHz stereo multi-speaker mixer with per-user overrides and soft peak limiting.
pub struct MultiSpeakerMixer {
    master_gain: f32,
    self_muted: bool,
    self_deafened: bool,
    limiter: SoftPeakLimiter,
    speakers: Vec<SpeakerEntry>,
    mix_scratch: [f32; STEREO_10MS_SAMPLES],
    aux_scratch: [f32; STEREO_10MS_SAMPLES],
    last_output_rms: f32,
    last_output_peak: f32,
    last_limiter_engaged: bool,
}

impl Default for MultiSpeakerMixer {
    fn default() -> Self {
        Self::new()
    }
}

impl MultiSpeakerMixer {
    /// Creates a new multi-speaker mixer at unity master gain.
    pub fn new() -> Self {
        Self {
            master_gain: DEFAULT_GAIN,
            self_muted: false,
            self_deafened: false,
            limiter: SoftPeakLimiter::default(),
            speakers: Vec::with_capacity(32),
            mix_scratch: [0.0; STEREO_10MS_SAMPLES],
            aux_scratch: [0.0; STEREO_10MS_SAMPLES],
            last_output_rms: 0.0,
            last_output_peak: 0.0,
            last_limiter_engaged: false,
        }
    }

    /// Sets the master output gain multiplier within `0.0..=2.0`.
    pub fn set_master_gain(&mut self, gain: f32) -> Result<(), AudioError> {
        self.master_gain = validate_gain(gain)?;
        Ok(())
    }

    /// Returns the current master gain multiplier.
    pub const fn master_gain(&self) -> f32 {
        self.master_gain
    }

    /// Updates local self-mute state reflected in mixer telemetry.
    pub fn set_self_muted(&mut self, muted: bool) {
        self.self_muted = muted;
    }

    /// Updates local self-deafen state; when `true`, all mixed playback is silenced.
    pub fn set_self_deafened(&mut self, deafened: bool) {
        self.self_deafened = deafened;
    }

    /// Sets a participant's local gain multiplier within `0.0..=2.0`.
    pub fn set_participant_gain(&mut self, user: &UserKey, gain: f32) -> Result<(), AudioError> {
        let gain = validate_gain(gain)?;
        let idx = self.find_or_insert_speaker(user);
        self.speakers[idx].gain = gain;
        Ok(())
    }

    /// Sets a participant's local mute flag.
    pub fn set_participant_muted(&mut self, user: &UserKey, muted: bool) {
        let idx = self.find_or_insert_speaker(user);
        self.speakers[idx].muted = muted;
    }

    /// Resets all per-participant overrides back to defaults.
    pub fn clear_participant_overrides(&mut self) {
        self.speakers.clear();
    }

    /// Returns the latest `(output_rms, output_peak, limiter_engaged)` telemetry.
    pub const fn output_levels(&self) -> (f32, f32, bool) {
        (
            self.last_output_rms,
            self.last_output_peak,
            self.last_limiter_engaged,
        )
    }

    /// Mixes one 10 ms 48 kHz stereo quantum across all active speakers and auxiliary tracks.
    ///
    /// Performs zero heap allocations once all active `UserKey`s have been registered.
    pub fn mix_10ms(
        &mut self,
        speakers: &[SpeakerAudioFrame],
        aux_tracks: &[&dyn AuxiliaryAudioTrack],
        out_48khz_stereo: &mut [f32],
    ) -> Result<(f32, f32, bool), AudioError> {
        self.mix_10ms_iter(speakers, aux_tracks.iter().copied(), out_48khz_stereo)
    }

    /// Zero-allocation variant accepting `Arc<dyn AuxiliaryAudioTrack>` slices directly.
    pub(crate) fn mix_10ms_arcs(
        &mut self,
        speakers: &[SpeakerAudioFrame],
        aux_tracks: &[Arc<dyn AuxiliaryAudioTrack>],
        out_48khz_stereo: &mut [f32],
    ) -> Result<(f32, f32, bool), AudioError> {
        self.mix_10ms_iter(
            speakers,
            aux_tracks.iter().map(Arc::as_ref),
            out_48khz_stereo,
        )
    }

    fn mix_10ms_iter<'a>(
        &mut self,
        speakers: &[SpeakerAudioFrame],
        aux_tracks: impl Iterator<Item = &'a dyn AuxiliaryAudioTrack>,
        out_48khz_stereo: &mut [f32],
    ) -> Result<(f32, f32, bool), AudioError> {
        if out_48khz_stereo.len() < STEREO_10MS_SAMPLES {
            return Err(AudioError::InvalidParameter(format!(
                "mixer output buffer len {} < required {STEREO_10MS_SAMPLES}",
                out_48khz_stereo.len()
            )));
        }

        for entry in &mut self.speakers {
            entry.begin_frame();
        }
        self.mix_scratch.fill(0.0);

        if !self.self_deafened {
            for frame in speakers {
                let idx = self.find_or_insert_speaker(&frame.user);
                let gain = self.speakers[idx].gain;
                let muted = self.speakers[idx].muted;
                if muted || gain == 0.0 || frame.channels == 0 || frame.pcm_48khz.is_empty() {
                    continue;
                }
                let ch_count = usize::from(frame.channels);
                let avail_frames =
                    (frame.pcm_48khz.len() / ch_count).min(INTERNAL_FRAME_SAMPLES_MONO);
                let entry = &mut self.speakers[idx];

                if ch_count == 1 {
                    for i in 0..avail_frames {
                        let s = sanitize_sample(frame.pcm_48khz[i]) * gain;
                        self.mix_scratch[i * 2] += s;
                        self.mix_scratch[i * 2 + 1] += s;
                        entry.record_sample(s);
                    }
                } else {
                    for i in 0..avail_frames {
                        let base = i * ch_count;
                        let left = sanitize_sample(frame.pcm_48khz[base]) * gain;
                        let right = sanitize_sample(frame.pcm_48khz[base + 1]) * gain;
                        self.mix_scratch[i * 2] += left;
                        self.mix_scratch[i * 2 + 1] += right;
                        entry.record_sample(0.5 * (left + right));
                    }
                }
            }

            for entry in &mut self.speakers {
                entry.finish_frame();
            }
        }

        for aux in aux_tracks {
            let gain = aux.gain();
            if (self.self_deafened && !aux.audible_when_deafened())
                || aux.is_muted()
                || !gain.is_finite()
                || gain <= 0.0
            {
                continue;
            }
            let aux_gain = gain.clamp(0.0, 2.0);
            self.aux_scratch.fill(0.0);
            let written = aux
                .pull_48khz_stereo(&mut self.aux_scratch)
                .min(STEREO_10MS_SAMPLES);
            for i in 0..written {
                self.mix_scratch[i] += sanitize_sample(self.aux_scratch[i]) * aux_gain;
            }
        }

        for sample in &mut self.mix_scratch {
            *sample = sanitize_sample(*sample) * self.master_gain;
        }
        let limiter_engaged = self.limiter.process_in_place(&mut self.mix_scratch);
        out_48khz_stereo[..STEREO_10MS_SAMPLES].copy_from_slice(&self.mix_scratch);

        let (rms, peak) = compute_rms_peak(&out_48khz_stereo[..STEREO_10MS_SAMPLES]);
        self.last_output_rms = rms;
        self.last_output_peak = peak;
        self.last_limiter_engaged = limiter_engaged;
        Ok((rms, peak, limiter_engaged))
    }

    /// Returns a snapshot of current master and per-speaker mixer telemetry.
    pub fn snapshot(&self) -> AudioMixerSnapshot {
        AudioMixerSnapshot {
            master_gain: self.master_gain,
            self_muted: self.self_muted,
            self_deafened: self.self_deafened,
            limiter_engaged: self.last_limiter_engaged,
            channels: self
                .speakers
                .iter()
                .map(SpeakerEntry::to_channel_state)
                .collect(),
        }
    }

    fn find_or_insert_speaker(&mut self, user: &UserKey) -> usize {
        if let Some(pos) = self.speakers.iter().position(|entry| &entry.user == user) {
            pos
        } else {
            self.speakers.push(SpeakerEntry::new(user.clone()));
            self.speakers.len() - 1
        }
    }
}
