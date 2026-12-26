//! Black-box acceptance tests for AEC3, NS, AGC2, runtime toggles, and bypass (Issue #7).

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use emumble_audio::{
    AudioDspParams, AudioEngine, AudioStreamConfig, AudioTransmissionMode,
    INTERNAL_FRAME_SAMPLES_MONO, INTERNAL_SAMPLE_RATE_HZ, LiveAudioEngine, MockAudioHal,
    STEREO_10MS_SAMPLES, SpeakerAudioFrame, VoiceDspPipeline, VoicePlaybackSource,
    compute_rms_peak,
};
use emumble_core::ids::UserKey;

use crate::helpers::{
    RecordingSink, pseudo_noise, rms_energy, sine_wave, speech_like_frame, wait_until,
};

struct BroadbandSpeakerSource {
    user: UserKey,
    seed: AtomicU64,
}

impl BroadbandSpeakerSource {
    fn new(name: &str) -> Self {
        Self {
            user: UserKey::name(name).expect("valid user"),
            seed: AtomicU64::new(0xAE30_0001),
        }
    }
}

impl VoicePlaybackSource for BroadbandSpeakerSource {
    fn pull_frames(&self, out: &mut Vec<SpeakerAudioFrame>, _now: Instant) {
        let s = self.seed.fetch_add(1, Ordering::Relaxed);
        out.push(SpeakerAudioFrame {
            user: self.user.clone(),
            session_id: 1,
            pcm_48khz: pseudo_noise(INTERNAL_FRAME_SAMPLES_MONO, 0.35, s),
            channels: 1,
        });
    }
}

#[test]
fn aec3_attenuates_delayed_acoustic_echo_by_over_10_db() {
    let mut dsp = VoiceDspPipeline::new(true, false, false);
    assert!(dsp.aec_enabled() && !dsp.noise_suppression_enabled() && !dsp.agc_enabled());
    assert!(!dsp.is_bypassed());

    let delay_samples = INTERNAL_FRAME_SAMPLES_MONO * 2; // 20 ms acoustic delay
    let mut delay_line = VecDeque::from(vec![0.0_f32; delay_samples]);
    let mut out = vec![0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];

    let mut echo_rms_sum = 0.0_f32;
    let mut residual_rms_sum = 0.0_f32;
    let eval_start = 220;
    let total_frames = 300;

    for idx in 0..total_frames {
        let far_mono = pseudo_noise(INTERNAL_FRAME_SAMPLES_MONO, 0.35, 0xEC40_0001 + idx as u64);
        let mut far_stereo = Vec::with_capacity(STEREO_10MS_SAMPLES);
        for &s in &far_mono {
            far_stereo.push(s);
            far_stereo.push(s);
        }
        dsp.process_render_10ms(&far_stereo).unwrap();

        let mut near_echo = Vec::with_capacity(INTERNAL_FRAME_SAMPLES_MONO);
        for &s in &far_mono {
            delay_line.push_back(s);
            near_echo.push(delay_line.pop_front().unwrap_or(0.0) * 0.45);
        }
        dsp.process_capture_10ms(&near_echo, 20, &mut out).unwrap();

        if idx >= eval_start {
            echo_rms_sum += rms_energy(&near_echo);
            residual_rms_sum += rms_energy(&out);
        }
    }

    let erle_db = 20.0 * (echo_rms_sum / residual_rms_sum.max(1e-7)).log10();
    assert!(
        erle_db > 10.0,
        "expected AEC3 ERLE > 10 dB, measured {erle_db:.2} dB"
    );
}

#[test]
fn live_engine_aec3_suppresses_mock_hal_coupled_echo() {
    let hal = Arc::new(MockAudioHal::new());
    hal.set_echo_coupling(240, 0.6);
    let source = Arc::new(BroadbandSpeakerSource::new("far-end"));
    let sink = Arc::new(RecordingSink::new());

    let engine = LiveAudioEngine::with_hal(hal)
        .with_playback_source(source)
        .with_capture_sink(sink.clone());

    engine
        .configure_dsp(AudioDspParams {
            aec_enabled: false,
            noise_suppression_enabled: false,
            agc_enabled: false,
            transmission_mode: AudioTransmissionMode::Continuous,
            ..Default::default()
        })
        .unwrap();
    engine
        .start_playback(AudioStreamConfig::default_playback())
        .unwrap();
    engine
        .start_capture(AudioStreamConfig::default_capture())
        .unwrap();

    assert!(
        wait_until(Duration::from_secs(4), || {
            let recent = sink.recent_tail(5);
            recent.len() == 5
                && recent
                    .iter()
                    .all(|(pcm, tx)| *tx && compute_rms_peak(pcm).0 > 0.05)
        }),
        "timed out waiting for baseline coupled echo: recent_len={} rms={:?}",
        sink.recent_tail(5).len(),
        sink.recent_tail(5)
            .iter()
            .map(|(pcm, tx)| (*tx, compute_rms_peak(pcm).0))
            .collect::<Vec<_>>()
    );
    let baseline = sink.take();
    let baseline_rms = baseline
        .iter()
        .rev()
        .take(5)
        .map(|(pcm, _)| compute_rms_peak(pcm).0)
        .sum::<f32>()
        / baseline.len().clamp(1, 5) as f32;

    engine
        .configure_dsp(AudioDspParams {
            aec_enabled: true,
            noise_suppression_enabled: false,
            agc_enabled: false,
            transmission_mode: AudioTransmissionMode::Continuous,
            ..Default::default()
        })
        .unwrap();
    thread::sleep(Duration::from_millis(500));
    let _ = sink.take();

    assert!(
        wait_until(Duration::from_secs(5), || {
            let recent = sink.recent_tail(5);
            recent.len() == 5
                && recent
                    .iter()
                    .all(|(pcm, _)| compute_rms_peak(pcm).0 < baseline_rms * 0.45)
        }),
        "timed out waiting for AEC3 echo suppression (baseline_rms={baseline_rms}): recent_len={} rms={:?}",
        sink.recent_tail(5).len(),
        sink.recent_tail(5)
            .iter()
            .map(|(pcm, tx)| (*tx, compute_rms_peak(pcm).0))
            .collect::<Vec<_>>()
    );

    engine.stop_capture().unwrap();
    engine.stop_playback().unwrap();
}

#[test]
fn noise_suppression_attenuates_stationary_noise_floor() {
    let mut ns_off = VoiceDspPipeline::new(false, false, false);
    let mut ns_on = VoiceDspPipeline::new(false, true, false);
    let mut out_off = vec![0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];
    let mut out_on = vec![0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];

    // Warm up on speech + noise, then inspect noise-only frames.
    let mut off_energy = 0.0_f32;
    let mut on_energy = 0.0_f32;
    for idx in 0..140 {
        let noise = pseudo_noise(INTERNAL_FRAME_SAMPLES_MONO, 0.05, 0xCAFE_0001 + idx as u64);
        let mut frame = noise.clone();
        if idx < 40 {
            let speech = speech_like_frame(0.45, idx);
            for (dst, src) in frame.iter_mut().zip(speech.iter()) {
                *dst += *src;
            }
        }
        ns_off
            .process_capture_10ms(&frame, 0, &mut out_off)
            .unwrap();
        ns_on.process_capture_10ms(&frame, 0, &mut out_on).unwrap();
        if idx >= 100 {
            off_energy += rms_energy(&out_off);
            on_energy += rms_energy(&out_on);
        }
    }

    assert!(
        on_energy < off_energy * 0.5,
        "expected NS to attenuate noise floor: off={off_energy}, on={on_energy}"
    );
}

#[test]
fn agc2_boosts_quiet_signal_and_prevents_loud_clipping() {
    let mut agc_quiet = VoiceDspPipeline::new(false, false, true);
    let quiet_amp = 10.0_f32.powf(-35.0 / 20.0); // ~ -35 dBFS
    let mut out = vec![0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];
    let mut quiet_in_rms = 0.0_f32;
    let mut quiet_out_rms = 0.0_f32;

    for idx in 0..120 {
        let frame = sine_wave(
            400.0,
            quiet_amp,
            INTERNAL_SAMPLE_RATE_HZ,
            INTERNAL_FRAME_SAMPLES_MONO,
            idx * INTERNAL_FRAME_SAMPLES_MONO,
        );
        agc_quiet.process_capture_10ms(&frame, 0, &mut out).unwrap();
        if idx >= 90 {
            quiet_in_rms += rms_energy(&frame);
            quiet_out_rms += rms_energy(&out);
        }
    }
    assert!(
        quiet_out_rms > quiet_in_rms * 1.5,
        "expected AGC2 boost on -35 dBFS signal: in={quiet_in_rms}, out={quiet_out_rms}"
    );

    let mut agc_loud = VoiceDspPipeline::new(false, false, true);
    let loud_amp = 10.0_f32.powf(-3.0 / 20.0); // ~ -3 dBFS
    for idx in 0..60 {
        let frame = sine_wave(
            400.0,
            loud_amp,
            INTERNAL_SAMPLE_RATE_HZ,
            INTERNAL_FRAME_SAMPLES_MONO,
            idx * INTERNAL_FRAME_SAMPLES_MONO,
        );
        agc_loud.process_capture_10ms(&frame, 0, &mut out).unwrap();
        assert!(
            out.iter()
                .all(|&s| s.is_finite() && (-1.0..=1.0).contains(&s)),
            "AGC2 loud output must stay within [-1.0, 1.0]"
        );
    }
}

#[test]
fn runtime_toggles_and_clean_sample_for_sample_bypass() {
    let mut dsp = VoiceDspPipeline::new(true, true, true);
    assert!(!dsp.is_bypassed());

    // Toggle individual stages independently.
    dsp.set_toggles(false, true, false);
    assert!(!dsp.aec_enabled() && dsp.noise_suppression_enabled() && !dsp.agc_enabled());
    assert!(!dsp.is_bypassed());

    // Disable all three -> clean bypass.
    dsp.set_toggles(false, false, false);
    assert!(dsp.is_bypassed());

    let input: Vec<f32> = (0..INTERNAL_FRAME_SAMPLES_MONO)
        .map(|i| ((i as f32) / 480.0 - 0.5) * 0.75)
        .collect();
    let mut output = vec![0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];
    dsp.process_capture_10ms(&input, 20, &mut output).unwrap();
    assert_eq!(output, input);
}
