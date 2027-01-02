//! 10 ms capture, mix/render, AEC3 alignment, speaker staging, and DSP execution loop.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use emumble_core::ids::UserKey;
use emumble_core::lock_unpoisoned;

use super::SharedEngineState;
use super::recovery::{CaptureStreamSlot, PlaybackStreamSlot, RecoveryState};
use crate::dsp::{TransmissionGate, TransmissionGateStatus, VoiceDspPipeline};
use crate::mixer::{MultiSpeakerMixer, STEREO_10MS_SAMPLES, compute_rms_peak};
use crate::ports::{
    AudioTelemetryListener, AuxiliaryAudioTrack, SpeakerAudioFrame, VoiceCaptureSink,
    VoicePlaybackSource,
};
use crate::traits::{AudioStreamConfig, INTERNAL_FRAME_SAMPLES_MONO};

const MAX_PLAYBACK_WATERMARK_MS: usize = 60;
const NOMINAL_HW_BUFFER_MS: usize = 20;

#[derive(Default)]
pub(super) struct StreamSlots {
    pub desired_capture: Option<AudioStreamConfig>,
    pub desired_playback: Option<AudioStreamConfig>,
    pub capture: Option<CaptureStreamSlot>,
    pub playback: Option<PlaybackStreamSlot>,
    pub capture_recovery: Option<RecoveryState>,
    pub playback_recovery: Option<RecoveryState>,
    pub accum_cap_overruns: u64,
    pub accum_cap_underruns: u64,
    pub accum_pb_underruns: u64,
    pub last_fallback_note: Option<String>,
}

impl StreamSlots {
    pub(super) fn retire_capture(&mut self) {
        if let Some(slot) = self.capture.take() {
            self.accum_cap_overruns += slot.consumer.overrun_count();
            self.accum_cap_underruns += slot.consumer.underrun_count();
        }
    }

    pub(super) fn retire_playback(&mut self) {
        if let Some(slot) = self.playback.take() {
            self.accum_pb_underruns += slot.producer.underrun_count();
        }
    }

    pub(super) fn capture_counters(&self) -> (u64, u64) {
        let (ov, un) = self.capture.as_ref().map_or((0, 0), |s| {
            (s.consumer.overrun_count(), s.consumer.underrun_count())
        });
        (self.accum_cap_overruns + ov, self.accum_cap_underruns + un)
    }

    pub(super) fn playback_underruns(&self) -> u64 {
        let un = self
            .playback
            .as_ref()
            .map_or(0, |s| s.producer.underrun_count());
        self.accum_pb_underruns + un
    }
}

#[derive(Default)]
struct SpeakerBuffers {
    speakers: Vec<BufferedSpeaker>,
}

struct BufferedSpeaker {
    user: UserKey,
    session_id: u32,
    channels: u16,
    pcm: Vec<f32>,
    offset: usize,
}

impl SpeakerBuffers {
    fn new() -> Self {
        Self {
            speakers: Vec::with_capacity(16),
        }
    }

    /// Appends newly pulled playback frames to each speaker's remaining PCM queue.
    fn stage(&mut self, frames: &mut Vec<SpeakerAudioFrame>) {
        for frame in frames.drain(..) {
            if frame.channels == 0 || frame.pcm_48khz.is_empty() {
                continue;
            }
            let pos = self
                .speakers
                .iter()
                .position(|s| s.session_id == frame.session_id);
            let slot = match pos {
                Some(idx)
                    if self.speakers[idx].channels == frame.channels
                        && self.speakers[idx].user == frame.user =>
                {
                    &mut self.speakers[idx]
                }
                Some(idx) => {
                    let slot = &mut self.speakers[idx];
                    slot.pcm.clear();
                    slot.offset = 0;
                    slot.user = frame.user.clone();
                    slot.channels = frame.channels;
                    slot
                }
                None => {
                    self.speakers.push(BufferedSpeaker {
                        user: frame.user.clone(),
                        session_id: frame.session_id,
                        channels: frame.channels,
                        pcm: Vec::new(),
                        offset: 0,
                    });
                    self.speakers.last_mut().expect("pushed speaker")
                }
            };
            if slot.offset >= slot.pcm.len() {
                slot.pcm.clear();
                slot.offset = 0;
            }
            slot.pcm.extend_from_slice(&frame.pcm_48khz);
        }
    }

    /// Writes at most one 10 ms chunk per active speaker into `pool`, reusing allocations.
    ///
    /// Returns the number of active frames written to `pool[..count]`.
    fn take_10ms(&mut self, pool: &mut Vec<SpeakerAudioFrame>) -> usize {
        let mut active = 0;
        for slot in &mut self.speakers {
            let ch = usize::from(slot.channels.max(1));
            let remaining = slot.pcm.len().saturating_sub(slot.offset) / ch;
            if remaining == 0 {
                continue;
            }
            let frames = remaining.min(INTERNAL_FRAME_SAMPLES_MONO);
            let start = slot.offset;
            let end = start + frames * ch;
            if let Some(dst) = pool.get_mut(active) {
                if dst.user != slot.user {
                    dst.user = slot.user.clone();
                }
                dst.session_id = slot.session_id;
                dst.channels = slot.channels;
                dst.pcm_48khz.clear();
                dst.pcm_48khz.extend_from_slice(&slot.pcm[start..end]);
            } else {
                pool.push(SpeakerAudioFrame {
                    user: slot.user.clone(),
                    session_id: slot.session_id,
                    pcm_48khz: slot.pcm[start..end].to_vec(),
                    channels: slot.channels,
                });
            }
            active += 1;
            slot.offset = end;
            if slot.offset >= slot.pcm.len() {
                slot.pcm.clear();
                slot.offset = 0;
            }
        }
        self.speakers.retain(|s| !s.pcm.is_empty());
        active
    }
}

pub(super) struct DspContext {
    pub dsp: VoiceDspPipeline,
    pub gate: TransmissionGate,
    pub mixer: MultiSpeakerMixer,
    pub cached_playback_source: Option<Arc<dyn VoicePlaybackSource>>,
    pub cached_capture_sink: Option<Arc<dyn VoiceCaptureSink>>,
    pub cached_telemetry: Option<Arc<dyn AudioTelemetryListener>>,
    pub cached_aux: Vec<Arc<dyn AuxiliaryAudioTrack>>,
    speaker_buffers: SpeakerBuffers,
    speaker_frames: Vec<SpeakerAudioFrame>,
    mix_frames: Vec<SpeakerAudioFrame>,
    mix_48k_stereo: [f32; STEREO_10MS_SAMPLES],
    post_dsp_mono: [f32; INTERNAL_FRAME_SAMPLES_MONO],
    pub last_gate: TransmissionGateStatus,
    pub last_input_rms: f32,
    pub last_input_peak: f32,
    seen_dsp_gen: u64,
    seen_overrides_gen: u64,
    seen_clear_seq: u64,
    seen_ports_gen: u64,
    seen_aux_gen: u64,
}

impl DspContext {
    pub(super) fn new(shared: &SharedEngineState) -> Self {
        let params = *lock_unpoisoned(&shared.dsp_params);
        let dsp = VoiceDspPipeline::from_params(&params);
        let mut gate = TransmissionGate::default();
        let _ = gate.apply_params(&params);
        Self {
            dsp,
            gate,
            mixer: MultiSpeakerMixer::new(),
            cached_playback_source: lock_unpoisoned(&shared.playback_source).clone(),
            cached_capture_sink: lock_unpoisoned(&shared.capture_sink).clone(),
            cached_telemetry: lock_unpoisoned(&shared.telemetry_listener).clone(),
            cached_aux: lock_unpoisoned(&shared.aux_tracks).clone(),
            speaker_buffers: SpeakerBuffers::new(),
            speaker_frames: Vec::with_capacity(16),
            mix_frames: Vec::with_capacity(16),
            mix_48k_stereo: [0.0; STEREO_10MS_SAMPLES],
            post_dsp_mono: [0.0; INTERNAL_FRAME_SAMPLES_MONO],
            last_gate: TransmissionGateStatus::default(),
            last_input_rms: 0.0,
            last_input_peak: 0.0,
            seen_dsp_gen: shared.dsp_generation.load(Ordering::Acquire),
            seen_overrides_gen: shared.overrides_generation.load(Ordering::Acquire),
            seen_clear_seq: shared.clear_overrides_seq.load(Ordering::Acquire),
            seen_ports_gen: shared.ports_generation.load(Ordering::Acquire),
            seen_aux_gen: shared.aux_generation.load(Ordering::Acquire),
        }
    }

    pub(super) fn reset_capture_state(&mut self) {
        self.gate.ptt.reset();
        self.gate.vad.reset();
        self.last_gate = TransmissionGateStatus::default();
        self.last_input_rms = 0.0;
        self.last_input_peak = 0.0;
    }

    pub(super) fn reset_playback_state(&mut self) {
        self.mix_48k_stereo.fill(0.0);
    }

    pub(super) fn sync_config(&mut self, shared: &SharedEngineState) {
        let _ = self.mixer.set_master_gain(shared.master_gain());
        let self_muted = shared.self_muted.load(Ordering::Acquire);
        let self_deafened = shared.self_deafened.load(Ordering::Acquire);
        self.mixer.set_self_muted(self_muted);
        self.mixer.set_self_deafened(self_deafened);
        self.gate.self_muted = self_muted;
        self.gate.self_deafened = self_deafened;
        self.gate
            .ptt
            .set_key_held(shared.ptt_held.load(Ordering::Acquire));

        let dsp_gen = shared.dsp_generation.load(Ordering::Acquire);
        if dsp_gen != self.seen_dsp_gen {
            let params = *lock_unpoisoned(&shared.dsp_params);
            self.dsp.set_toggles(
                params.aec_enabled,
                params.noise_suppression_enabled,
                params.agc_enabled,
            );
            let _ = self.gate.apply_params(&params);
            self.seen_dsp_gen = dsp_gen;
        }

        let clear_seq = shared.clear_overrides_seq.load(Ordering::Acquire);
        if clear_seq != self.seen_clear_seq {
            self.mixer.clear_participant_overrides();
            self.seen_clear_seq = clear_seq;
        }

        let ov_gen = shared.overrides_generation.load(Ordering::Acquire);
        if ov_gen != self.seen_overrides_gen {
            let overrides = lock_unpoisoned(&shared.participant_overrides);
            for entry in overrides.iter() {
                let _ = self.mixer.set_participant_gain(&entry.user, entry.gain);
                self.mixer.set_participant_muted(&entry.user, entry.muted);
            }
            self.seen_overrides_gen = ov_gen;
        }

        let ports_gen = shared.ports_generation.load(Ordering::Acquire);
        if ports_gen != self.seen_ports_gen {
            self.cached_playback_source = lock_unpoisoned(&shared.playback_source).clone();
            self.cached_capture_sink = lock_unpoisoned(&shared.capture_sink).clone();
            self.cached_telemetry = lock_unpoisoned(&shared.telemetry_listener).clone();
            self.seen_ports_gen = ports_gen;
        }

        let aux_gen = shared.aux_generation.load(Ordering::Acquire);
        if aux_gen != self.seen_aux_gen {
            self.cached_aux = lock_unpoisoned(&shared.aux_tracks).clone();
            self.seen_aux_gen = aux_gen;
        }
    }

    pub(super) fn process_capture_driven(&mut self, slots: &mut StreamSlots) {
        let StreamSlots {
            capture, playback, ..
        } = slots;
        let Some(cap) = capture.as_mut() else {
            return;
        };

        let cap_rate = usize::try_from(cap.stream.negotiated_config.sample_rate_hz)
            .unwrap_or(48_000)
            .max(1);
        let cap_ch = usize::from(cap.stream.negotiated_config.channels.max(1));

        for _ in 0..8 {
            let avail = cap.consumer.available_samples();
            let aligned_to_pop = (avail.min(cap.scratch_hw.len()) / cap_ch) * cap_ch;
            if aligned_to_pop == 0 {
                break;
            }
            let read = cap
                .consumer
                .pop_partial(&mut cap.scratch_hw[..aligned_to_pop]);
            let aligned_read = (read / cap_ch) * cap_ch;
            if aligned_read == 0 {
                break;
            }
            let cap_queued_ms = (cap.consumer.available_samples() * 1000) / (cap_rate * cap_ch);

            let _ = cap
                .resampler
                .push_interleaved(&cap.scratch_hw[..aligned_read], |frame_48k| {
                    if let Some(pb) = playback.as_mut() {
                        self.step_render_10ms(Some(pb));
                    }
                    let pb_ms = playback.as_ref().map_or(0, playback_queued_ms);
                    let delay_ms = (pb_ms + cap_queued_ms + NOMINAL_HW_BUFFER_MS).clamp(0, 500);
                    let _ = self.dsp.process_capture_10ms(
                        frame_48k,
                        delay_ms as i32,
                        &mut self.post_dsp_mono,
                    );
                    self.last_gate = self.gate.evaluate_10ms(&self.post_dsp_mono);
                    let (rms, peak) = compute_rms_peak(&self.post_dsp_mono);
                    self.last_input_rms = rms;
                    self.last_input_peak = peak;
                    if let Some(sink) = &self.cached_capture_sink {
                        let _ = sink
                            .push_capture_frame(&self.post_dsp_mono, self.last_gate.transmitting);
                    }
                });
        }
    }

    pub(super) fn step_render_10ms(&mut self, playback: Option<&mut PlaybackStreamSlot>) {
        self.speaker_frames.clear();
        if let Some(source) = &self.cached_playback_source {
            source.pull_frames(&mut self.speaker_frames, Instant::now());
        }
        self.speaker_buffers.stage(&mut self.speaker_frames);
        let active_count = self.speaker_buffers.take_10ms(&mut self.mix_frames);

        let _ = self.mixer.mix_10ms_arcs(
            &self.mix_frames[..active_count],
            &self.cached_aux,
            &mut self.mix_48k_stereo,
        );
        let _ = self.dsp.process_render_10ms(&self.mix_48k_stereo);

        let Some(pb) = playback else {
            return;
        };
        if playback_queued_ms(pb) > MAX_PLAYBACK_WATERMARK_MS {
            return;
        }
        if let Ok(written) = pb
            .resampler
            .process_48khz_stereo(&self.mix_48k_stereo, &mut pb.scratch_hw)
        {
            let _ = pb
                .producer
                .push_samples_zero_alloc(&pb.scratch_hw[..written]);
        }
    }
}

fn playback_queued_ms(pb: &PlaybackStreamSlot) -> usize {
    let queued = pb
        .producer
        .capacity()
        .saturating_sub(pb.producer.available_write());
    let rate = usize::try_from(pb.stream.negotiated_config.sample_rate_hz)
        .unwrap_or(48_000)
        .max(1);
    let ch = usize::from(pb.stream.negotiated_config.channels.max(1));
    (queued * 1000) / (rate * ch)
}
