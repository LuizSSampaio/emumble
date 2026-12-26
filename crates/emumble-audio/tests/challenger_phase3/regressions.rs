use emumble_audio::{
    CaptureResampler, INTERNAL_FRAME_SAMPLES_MONO, MultiSpeakerMixer, STEREO_10MS_SAMPLES,
    SoftPeakLimiter, SpeakerAudioFrame, VadGate, VoiceDspPipeline,
};
use emumble_core::ids::UserKey;

#[test]
fn regression_capture_resampler_multichannel_f32_max_no_nan() {
    let mut cap = CaptureResampler::new(44_100, 8).unwrap();
    let in_buf = vec![f32::MAX; 4_096 * 8];
    cap.push_interleaved(&in_buf, |frame_48k| {
        for (idx, &v) in frame_48k.iter().enumerate() {
            assert!(v.is_finite(), "CaptureResampler emitted {v} at {idx}");
        }
    })
    .unwrap();
}

#[test]
fn regression_adversarial_floats_mixer_limiter_vad_and_dsp_unit_bounds() {
    let adv = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MIN_POSITIVE / 2.0,
        -f32::MIN_POSITIVE / 2.0,
        1e9_f32,
        -1e9_f32,
        -0.0_f32,
    ];
    let poison_pcm: Vec<f32> = (0..INTERNAL_FRAME_SAMPLES_MONO)
        .map(|i| adv[i % adv.len()])
        .collect();

    let mut lim_buf = poison_pcm.clone();
    let _ = SoftPeakLimiter::default().process_in_place(&mut lim_buf);
    assert!(
        lim_buf
            .iter()
            .all(|&v| v.is_finite() && (-1.0..=1.0).contains(&v))
    );

    let mut mixer = MultiSpeakerMixer::new();
    mixer.set_master_gain(2.0).unwrap();
    let frames = vec![SpeakerAudioFrame {
        user: UserKey::name("poison").unwrap(),
        session_id: 1,
        pcm_48khz: poison_pcm.clone(),
        channels: 1,
    }];
    let mut stereo_out = vec![0.0_f32; STEREO_10MS_SAMPLES];
    let (rms, peak, _) = mixer.mix_10ms(&frames, &[], &mut stereo_out).unwrap();
    assert!(rms.is_finite() && peak.is_finite() && peak <= 1.0);
    assert!(
        stereo_out
            .iter()
            .all(|&v| v.is_finite() && (-1.0..=1.0).contains(&v))
    );

    let mut vad = VadGate::new(-40.0, 0, 0).unwrap();
    let _ = vad.process_frame(&poison_pcm);
    assert!(vad.last_dbfs().is_finite());

    let stereo_render: Vec<f32> = (0..STEREO_10MS_SAMPLES)
        .map(|i| adv[i % adv.len()])
        .collect();
    let clean = vec![0.1_f32; INTERNAL_FRAME_SAMPLES_MONO];
    let clean_render = vec![0.1_f32; STEREO_10MS_SAMPLES];
    let mut cap_out = vec![0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];

    for aec in [false, true] {
        for ns in [false, true] {
            for agc in [false, true] {
                let mut dsp = VoiceDspPipeline::new(aec, ns, agc);
                dsp.process_render_10ms(&stereo_render).unwrap();
                dsp.process_capture_10ms(&poison_pcm, 20, &mut cap_out)
                    .unwrap();
                assert!(
                    cap_out
                        .iter()
                        .all(|&v| v.is_finite() && (-1.0..=1.0).contains(&v)),
                    "DSP({aec},{ns},{agc}) leaked non-finite or out-of-unit sample"
                );
                dsp.process_render_10ms(&clean_render).unwrap();
                dsp.process_capture_10ms(&clean, 20, &mut cap_out).unwrap();
                assert!(
                    cap_out
                        .iter()
                        .all(|&v| v.is_finite() && (-1.0..=1.0).contains(&v))
                );
            }
        }
    }
}
