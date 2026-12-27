//! 10 ms capture, mix/render, AEC3 alignment, and DSP execution loop.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use super::super::recovery::{CaptureStreamSlot, PlaybackStreamSlot, RecoveryState};
use super::super::state::SharedEngineState;
use super::speaker_buffers::SpeakerBuffers;
use crate::dsp::{TransmissionGate, TransmissionGateStatus, VoiceDspPipeline};
use crate::mixer::meters::compute_rms_peak;
use crate::mixer::{MultiSpeakerMixer, STEREO_10MS_SAMPLES};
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

pub(super) struct DspContext {
    pub dsp: VoiceDspPipeline,
    pub gate: TransmissionGate,
    pub mixer: MultiSpeakerMixer,
    pub cached_playback_source: Option<Arc<dyn VoicePlaybackSource>>,
    pub cached_capture_sink: Option<Arc<dyn VoiceCaptureSink>>,
    pub cached_telemetry: Option<Arc<dyn AudioTelemetryListener>>,
    pub cached_aux: Vec<Arc<dyn AuxiliaryAudioTrack>>,
    pub speaker_buffers: SpeakerBuffers,
    pub speaker_frames: Vec<SpeakerAudioFrame>,
    pub mix_frames: Vec<SpeakerAudioFrame>,
    pub mix_48k_stereo: [f32; STEREO_10MS_SAMPLES],
    pub post_dsp_mono: [f32; INTERNAL_FRAME_SAMPLES_MONO],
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
        let params = *shared.dsp_params.lock().expect("dsp params");
        let dsp = VoiceDspPipeline::from_params(&params);
        let mut gate = TransmissionGate::default();
        let _ = gate.apply_params(&params);
        Self {
            dsp,
            gate,
            mixer: MultiSpeakerMixer::new(),
            cached_playback_source: shared.playback_source.lock().expect("pb src").clone(),
            cached_capture_sink: shared.capture_sink.lock().expect("cap sink").clone(),
            cached_telemetry: shared.telemetry_listener.lock().expect("tel").clone(),
            cached_aux: shared.aux_tracks.lock().expect("aux").clone(),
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
            let params = *shared.dsp_params.lock().expect("dsp params");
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
            let overrides = shared.participant_overrides.lock().expect("overrides");
            for entry in overrides.iter() {
                let _ = self.mixer.set_participant_gain(&entry.user, entry.gain);
                self.mixer.set_participant_muted(&entry.user, entry.muted);
            }
            self.seen_overrides_gen = ov_gen;
        }

        let ports_gen = shared.ports_generation.load(Ordering::Acquire);
        if ports_gen != self.seen_ports_gen {
            self.cached_playback_source = shared.playback_source.lock().expect("pb src").clone();
            self.cached_capture_sink = shared.capture_sink.lock().expect("cap sink").clone();
            self.cached_telemetry = shared.telemetry_listener.lock().expect("tel").clone();
            self.seen_ports_gen = ports_gen;
        }

        let aux_gen = shared.aux_generation.load(Ordering::Acquire);
        if aux_gen != self.seen_aux_gen {
            self.cached_aux = shared.aux_tracks.lock().expect("aux").clone();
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
        self.speaker_buffers.take_10ms(&mut self.mix_frames);

        if self.cached_aux.is_empty() {
            let _ = self
                .mixer
                .mix_10ms(&self.mix_frames, &[], &mut self.mix_48k_stereo);
        } else {
            let refs: Vec<&dyn AuxiliaryAudioTrack> =
                self.cached_aux.iter().map(|t| t.as_ref()).collect();
            let _ = self
                .mixer
                .mix_10ms(&self.mix_frames, &refs, &mut self.mix_48k_stereo);
        }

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
