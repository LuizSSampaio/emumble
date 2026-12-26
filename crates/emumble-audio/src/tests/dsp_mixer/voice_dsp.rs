use std::collections::VecDeque;

use super::{interleave_stereo_from_mono, pseudo_noise, rms_power, speech_like_48k_frame};
use crate::{INTERNAL_FRAME_SAMPLES_MONO, VoiceDspPipeline};

#[test]
fn voice_dsp_bypass_is_sample_for_sample_exact() {
    let mut dsp = VoiceDspPipeline::new(false, false, false);
    assert!(dsp.is_bypassed());

    let mut input = speech_like_48k_frame(0.35, 0);
    input[5] = f32::NAN;
    input[6] = f32::NEG_INFINITY;
    input[7] = 1e9_f32;
    input[8] = -1e9_f32;

    let mut out = [0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];
    dsp.process_capture_10ms(&input, 20, &mut out)
        .expect("bypass capture succeeds");

    assert_eq!(out[5], 0.0);
    assert_eq!(out[6], 0.0);
    assert_eq!(out[7], 1.0);
    assert_eq!(out[8], -1.0);
    for i in 0..INTERNAL_FRAME_SAMPLES_MONO {
        if !(5..=8).contains(&i) {
            assert_eq!(out[i].to_bits(), input[i].to_bits());
        }
    }
}

#[test]
fn voice_dsp_aec3_achieves_over_10db_erle_echo_reduction() {
    let mut dsp = VoiceDspPipeline::new(true, false, false);
    let mut delay_line: VecDeque<Vec<f32>> = VecDeque::from(vec![
        vec![0.0; INTERNAL_FRAME_SAMPLES_MONO],
        vec![0.0; INTERNAL_FRAME_SAMPLES_MONO],
    ]);

    let mut echo_power_sum = 0.0_f64;
    let mut residual_power_sum = 0.0_f64;
    let mut out = [0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];

    for frame_idx in 0..320_u64 {
        let far_mono = pseudo_noise(INTERNAL_FRAME_SAMPLES_MONO, 0.35, 0xEC40_0001 + frame_idx);
        let far_stereo = interleave_stereo_from_mono(&far_mono);
        dsp.process_render_10ms(&far_stereo)
            .expect("render succeeds");

        delay_line.push_back(far_mono);
        let delayed = delay_line.pop_front().unwrap();
        let near_echo: Vec<f32> = delayed.iter().map(|&s| s * 0.4).collect();

        dsp.process_capture_10ms(&near_echo, 20, &mut out)
            .expect("capture succeeds");

        if frame_idx >= 240 {
            echo_power_sum += rms_power(&near_echo);
            residual_power_sum += rms_power(&out);
        }
    }

    let erle_db = 10.0 * (echo_power_sum / residual_power_sum.max(1e-12)).log10();
    assert!(
        erle_db > 10.0,
        "expected AEC3 ERLE > 10 dB, measured {erle_db:.2} dB"
    );
}

#[test]
fn voice_dsp_ns_attenuates_stationary_broadband_noise() {
    let mut dsp = VoiceDspPipeline::new(false, true, false);
    let mut out = [0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];
    let mut in_power = 0.0_f64;
    let mut out_power = 0.0_f64;

    for frame_idx in 0..100 {
        let noise = pseudo_noise(INTERNAL_FRAME_SAMPLES_MONO, 0.08, 0xCAFE_0001 + frame_idx);
        dsp.process_capture_10ms(&noise, 0, &mut out)
            .expect("NS capture succeeds");
        if frame_idx >= 60 {
            in_power += rms_power(&noise);
            out_power += rms_power(&out);
        }
    }

    let attenuation_db = 10.0 * (in_power / out_power.max(1e-12)).log10();
    assert!(
        attenuation_db > 6.0,
        "expected NS broadband noise attenuation > 6 dB, got {attenuation_db:.2} dB"
    );
}

#[test]
fn voice_dsp_agc2_boosts_quiet_signal_without_clipping() {
    let mut dsp = VoiceDspPipeline::new(false, false, true);
    let mut out = [0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];
    let mut quiet_in_power = 0.0_f64;
    let mut quiet_out_power = 0.0_f64;

    for frame_idx in 0..150 {
        let quiet = speech_like_48k_frame(0.02, frame_idx);
        dsp.process_capture_10ms(&quiet, 0, &mut out)
            .expect("AGC quiet succeeds");
        assert!(
            out.iter()
                .all(|&s| s.is_finite() && (-1.0..=1.0).contains(&s)),
            "AGC quiet output clipped"
        );
        if frame_idx >= 110 {
            quiet_in_power += rms_power(&quiet);
            quiet_out_power += rms_power(&out);
        }
    }

    assert!(
        quiet_out_power > quiet_in_power * 4.0,
        "expected AGC2 boost on quiet signal: in={quiet_in_power:.6}, out={quiet_out_power:.6}"
    );

    // Loud signal must never clip above [-1.0, 1.0].
    for frame_idx in 0..40 {
        let loud = speech_like_48k_frame(0.95, frame_idx);
        dsp.process_capture_10ms(&loud, 0, &mut out)
            .expect("AGC loud succeeds");
        assert!(
            out.iter()
                .all(|&s| s.is_finite() && (-1.0..=1.0).contains(&s)),
            "AGC loud output exceeded unit bounds"
        );
    }
}

#[test]
fn voice_dsp_runtime_toggles_switch_stages_independently() {
    let mut dsp = VoiceDspPipeline::new(true, true, true);
    assert!(dsp.aec_enabled());
    assert!(dsp.noise_suppression_enabled());
    assert!(dsp.agc_enabled());
    assert!(!dsp.is_bypassed());

    dsp.set_toggles(false, true, false);
    assert!(!dsp.aec_enabled());
    assert!(dsp.noise_suppression_enabled());
    assert!(!dsp.agc_enabled());
    assert!(!dsp.is_bypassed());

    dsp.set_toggles(false, false, false);
    assert!(dsp.is_bypassed());

    let frame = speech_like_48k_frame(0.4, 1);
    let mut out = [0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];
    dsp.process_capture_10ms(&frame, 0, &mut out).unwrap();
    assert_eq!(out.as_slice(), frame.as_slice());
}
