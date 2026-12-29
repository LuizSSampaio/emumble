//! Multi-speaker 48 kHz live audio mixer with per-user gain/mute, auxiliary tracks, and soft limiting.

pub mod limiter;
pub mod meters;

use emumble_core::ids::UserKey;

use crate::ports::{AuxiliaryAudioTrack, SpeakerAudioFrame};
use crate::sanitize::sanitize_sample;
use crate::traits::{
    AudioError, AudioMixerSnapshot, DEFAULT_GAIN, INTERNAL_FRAME_SAMPLES_MONO, validate_gain,
};
use limiter::SoftPeakLimiter;
use meters::{SpeakerEntry, compute_rms_peak};

/// Number of interleaved samples in a 10 ms 48 kHz stereo frame (`480 * 2`).
pub const STEREO_10MS_SAMPLES: usize = INTERNAL_FRAME_SAMPLES_MONO * 2;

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
