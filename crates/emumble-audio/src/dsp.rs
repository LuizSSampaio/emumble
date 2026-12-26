//! Real-time 48 kHz / 10 ms voice DSP pipeline (AEC3, NS, AGC2) and transmission gating.

pub mod ptt;
pub mod vad;

use sonora::config::{
    AdaptiveDigital, EchoCanceller, GainController2, HighPassFilter, MaxProcessingRate,
    NoiseSuppression, Pipeline,
};
use sonora::{AudioProcessing, Config, StreamConfig};

use self::ptt::PttGate;
use self::vad::VadGate;
use crate::mixer::meters::MIN_DBFS;
use crate::traits::{
    AudioDspParams, AudioError, AudioTransmissionMode, INTERNAL_FRAME_SAMPLES_MONO,
    INTERNAL_SAMPLE_RATE_HZ,
};

const STEREO_10MS_SAMPLES: usize = INTERNAL_FRAME_SAMPLES_MONO * 2;

#[inline]
fn sanitize(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}

fn build_sonora_config(aec: bool, ns: bool, agc: bool) -> Config {
    Config {
        pipeline: Pipeline {
            maximum_internal_processing_rate: MaxProcessingRate::Rate48kHz,
            ..Default::default()
        },
        high_pass_filter: (aec || ns).then(HighPassFilter::default),
        echo_canceller: aec.then(EchoCanceller::default),
        noise_suppression: ns.then(NoiseSuppression::default),
        gain_controller2: agc.then(|| GainController2 {
            adaptive_digital: Some(AdaptiveDigital::default()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Real-time 48 kHz / 10 ms WebRTC-compatible DSP pipeline (`sonora`: AEC3, NS, AGC2).
///
/// Pre-allocates all capture and stereo render scratch buffers at construction so steady-state
/// `process_render_10ms` and `process_capture_10ms` perform zero heap allocations.
pub struct VoiceDspPipeline {
    apm: AudioProcessing,
    aec_enabled: bool,
    noise_suppression_enabled: bool,
    agc_enabled: bool,
    render_in_l: [f32; INTERNAL_FRAME_SAMPLES_MONO],
    render_in_r: [f32; INTERNAL_FRAME_SAMPLES_MONO],
    render_out_l: [f32; INTERNAL_FRAME_SAMPLES_MONO],
    render_out_r: [f32; INTERNAL_FRAME_SAMPLES_MONO],
    capture_in: [f32; INTERNAL_FRAME_SAMPLES_MONO],
    capture_out: [f32; INTERNAL_FRAME_SAMPLES_MONO],
}

impl VoiceDspPipeline {
    /// Creates a 48 kHz / 10 ms voice DSP pipeline with the requested stage toggles.
    pub fn new(aec_enabled: bool, noise_suppression_enabled: bool, agc_enabled: bool) -> Self {
        let cfg = build_sonora_config(aec_enabled, noise_suppression_enabled, agc_enabled);
        let apm = AudioProcessing::builder()
            .config(cfg)
            .capture_config(StreamConfig::new(INTERNAL_SAMPLE_RATE_HZ, 1))
            .render_config(StreamConfig::new(INTERNAL_SAMPLE_RATE_HZ, 2))
            .build();
        Self {
            apm,
            aec_enabled,
            noise_suppression_enabled,
            agc_enabled,
            render_in_l: [0.0; INTERNAL_FRAME_SAMPLES_MONO],
            render_in_r: [0.0; INTERNAL_FRAME_SAMPLES_MONO],
            render_out_l: [0.0; INTERNAL_FRAME_SAMPLES_MONO],
            render_out_r: [0.0; INTERNAL_FRAME_SAMPLES_MONO],
            capture_in: [0.0; INTERNAL_FRAME_SAMPLES_MONO],
            capture_out: [0.0; INTERNAL_FRAME_SAMPLES_MONO],
        }
    }

    /// Creates a DSP pipeline initialized from [`AudioDspParams`].
    pub fn from_params(params: &AudioDspParams) -> Self {
        Self::new(
            params.aec_enabled,
            params.noise_suppression_enabled,
            params.agc_enabled,
        )
    }

    /// Updates AEC, NS, and AGC toggles at runtime, reconfiguring `sonora` only on changes.
    pub fn set_toggles(
        &mut self,
        aec_enabled: bool,
        noise_suppression_enabled: bool,
        agc_enabled: bool,
    ) {
        if (
            self.aec_enabled,
            self.noise_suppression_enabled,
            self.agc_enabled,
        ) == (aec_enabled, noise_suppression_enabled, agc_enabled)
        {
            return;
        }
        self.aec_enabled = aec_enabled;
        self.noise_suppression_enabled = noise_suppression_enabled;
        self.agc_enabled = agc_enabled;
        self.apm.apply_config(build_sonora_config(
            aec_enabled,
            noise_suppression_enabled,
            agc_enabled,
        ));
    }

    /// Returns `true` when all three DSP stages (AEC, NS, AGC) are disabled.
    pub const fn is_bypassed(&self) -> bool {
        !self.aec_enabled && !self.noise_suppression_enabled && !self.agc_enabled
    }

    /// Returns whether echo cancellation (AEC3) is enabled.
    pub const fn aec_enabled(&self) -> bool {
        self.aec_enabled
    }

    /// Returns whether noise suppression (NS) is enabled.
    pub const fn noise_suppression_enabled(&self) -> bool {
        self.noise_suppression_enabled
    }

    /// Returns whether automatic gain control (AGC2) is enabled.
    pub const fn agc_enabled(&self) -> bool {
        self.agc_enabled
    }

    /// Feeds one 10 ms 48 kHz interleaved stereo render reference frame (`960` samples) into AEC3.
    pub fn process_render_10ms(
        &mut self,
        render_48khz_stereo_interleaved: &[f32],
    ) -> Result<(), AudioError> {
        if render_48khz_stereo_interleaved.len() < STEREO_10MS_SAMPLES {
            return Err(AudioError::InvalidParameter(format!(
                "render frame len {} < required {STEREO_10MS_SAMPLES}",
                render_48khz_stereo_interleaved.len()
            )));
        }
        if !self.aec_enabled {
            return Ok(());
        }

        for i in 0..INTERNAL_FRAME_SAMPLES_MONO {
            self.render_in_l[i] = sanitize(render_48khz_stereo_interleaved[i * 2]);
            self.render_in_r[i] = sanitize(render_48khz_stereo_interleaved[i * 2 + 1]);
        }

        let src: [&[f32]; 2] = [&self.render_in_l, &self.render_in_r];
        let mut dest: [&mut [f32]; 2] = [&mut self.render_out_l, &mut self.render_out_r];
        self.apm
            .process_render_f32(&src, &mut dest)
            .map_err(|err| AudioError::InvalidParameter(format!("sonora render error: {err}")))
    }

    /// Processes one 10 ms 48 kHz mono near-end capture frame (`480` samples) into `out_mono`.
    ///
    /// When all three DSP stages are disabled, copies finite samples directly for a clean bypass.
    pub fn process_capture_10ms(
        &mut self,
        near_end_48khz_mono: &[f32],
        delay_ms: i32,
        out_mono: &mut [f32],
    ) -> Result<(), AudioError> {
        if near_end_48khz_mono.len() < INTERNAL_FRAME_SAMPLES_MONO {
            return Err(AudioError::InvalidParameter(format!(
                "capture frame len {} < required {INTERNAL_FRAME_SAMPLES_MONO}",
                near_end_48khz_mono.len()
            )));
        }
        if out_mono.len() < INTERNAL_FRAME_SAMPLES_MONO {
            return Err(AudioError::InvalidParameter(format!(
                "capture output len {} < required {INTERNAL_FRAME_SAMPLES_MONO}",
                out_mono.len()
            )));
        }

        if self.is_bypassed() {
            for i in 0..INTERNAL_FRAME_SAMPLES_MONO {
                out_mono[i] = sanitize(near_end_48khz_mono[i]).clamp(-1.0, 1.0);
            }
            return Ok(());
        }

        for i in 0..INTERNAL_FRAME_SAMPLES_MONO {
            self.capture_in[i] = sanitize(near_end_48khz_mono[i]);
        }
        if self.aec_enabled {
            let _ = self.apm.set_stream_delay_ms(delay_ms.clamp(0, 500));
        }
        let src: [&[f32]; 1] = [&self.capture_in];
        let mut dest: [&mut [f32]; 1] = [&mut self.capture_out];
        self.apm
            .process_capture_f32(&src, &mut dest)
            .map_err(|err| AudioError::InvalidParameter(format!("sonora capture error: {err}")))?;

        for i in 0..INTERNAL_FRAME_SAMPLES_MONO {
            out_mono[i] = sanitize(self.capture_out[i]).clamp(-1.0, 1.0);
        }
        Ok(())
    }
}

/// Snapshot produced by [`TransmissionGate`] for each 10 ms capture quantum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransmissionGateStatus {
    pub transmitting: bool,
    pub vad_open: bool,
    pub ptt_active: bool,
    pub input_dbfs: f32,
}

impl Default for TransmissionGateStatus {
    fn default() -> Self {
        Self {
            transmitting: false,
            vad_open: false,
            ptt_active: false,
            input_dbfs: MIN_DBFS,
        }
    }
}

/// Combined Continuous / VAD / PTT transmission gate respecting local mute and deafen flags.
#[derive(Debug, Clone, Default)]
pub struct TransmissionGate {
    pub mode: AudioTransmissionMode,
    pub ptt: PttGate,
    pub vad: VadGate,
    pub self_muted: bool,
    pub self_deafened: bool,
}

impl TransmissionGate {
    /// Applies updated DSP parameters to the gate without dropping active hold/tail state.
    pub fn apply_params(&mut self, params: &AudioDspParams) -> Result<(), AudioError> {
        params.validate()?;
        self.mode = params.transmission_mode;
        self.ptt.set_release_delay_ms(params.ptt_release_delay_ms)?;
        self.vad.configure(
            params.vad_threshold_db,
            params.vad_attack_ms,
            params.vad_hold_ms,
        )
    }

    /// Steps the transmission gate by one 10 ms frame and returns gating + level telemetry.
    pub fn evaluate_10ms(&mut self, post_dsp_mono: &[f32]) -> TransmissionGateStatus {
        let ptt_active = self.ptt.tick_10ms();
        let vad_open = self.vad.process_frame(post_dsp_mono);
        let raw_open = match self.mode {
            AudioTransmissionMode::Continuous => true,
            AudioTransmissionMode::PushToTalk => ptt_active,
            AudioTransmissionMode::VoiceActivity => vad_open,
        };
        let transmitting = raw_open && !self.self_muted && !self.self_deafened;
        TransmissionGateStatus {
            transmitting,
            vad_open,
            ptt_active,
            input_dbfs: self.vad.last_dbfs(),
        }
    }
}
