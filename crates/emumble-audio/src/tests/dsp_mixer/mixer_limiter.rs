use emumble_core::ids::UserKey;

use crate::{
    AuxiliaryAudioTrack, INTERNAL_FRAME_SAMPLES_MONO, MultiSpeakerMixer, STEREO_10MS_SAMPLES,
    SoftPeakLimiter, SpeakerAudioFrame,
};

struct TestAuxTrack {
    id: &'static str,
    gain: f32,
    muted: bool,
    sample: f32,
}

impl AuxiliaryAudioTrack for TestAuxTrack {
    fn track_id(&self) -> &str {
        self.id
    }

    fn gain(&self) -> f32 {
        self.gain
    }

    fn is_muted(&self) -> bool {
        self.muted
    }

    fn pull_48khz_stereo(&self, out_interleaved: &mut [f32]) -> usize {
        let len = out_interleaved.len().min(STEREO_10MS_SAMPLES);
        out_interleaved[..len].fill(self.sample);
        len
    }
}

fn speaker_frame(user: &UserKey, session_id: u32, pcm: Vec<f32>, ch: u16) -> SpeakerAudioFrame {
    SpeakerAudioFrame {
        user: user.clone(),
        session_id,
        pcm_48khz: pcm,
        channels: ch,
    }
}

#[test]
fn mixer_mixes_three_speakers_and_aux_with_gains_mutes_and_sanitization() {
    let mut mixer = MultiSpeakerMixer::new();
    let alice = UserKey::name("alice").unwrap();
    let bob = UserKey::name("bob").unwrap();
    let carol = UserKey::name("carol").unwrap();

    mixer.set_participant_gain(&alice, 0.5).unwrap();
    mixer.set_participant_muted(&bob, true);
    mixer.set_master_gain(1.5).unwrap();

    let mut alice_pcm = vec![0.2_f32; INTERNAL_FRAME_SAMPLES_MONO];
    alice_pcm[0] = f32::NAN;
    alice_pcm[1] = f32::INFINITY;
    let bob_pcm = vec![0.5_f32; INTERNAL_FRAME_SAMPLES_MONO];
    let carol_pcm = vec![0.1_f32; STEREO_10MS_SAMPLES];
    let aux = TestAuxTrack {
        id: "vdo-screen",
        gain: 0.5,
        muted: false,
        sample: 0.1,
    };

    let frames = vec![
        speaker_frame(&alice, 1, alice_pcm, 1),
        speaker_frame(&bob, 2, bob_pcm, 1),
        speaker_frame(&carol, 3, carol_pcm, 2),
    ];
    let aux_list: [&dyn AuxiliaryAudioTrack; 1] = [&aux];
    let mut out = [0.0_f32; STEREO_10MS_SAMPLES];
    let (rms, peak, limited) = mixer.mix_10ms(&frames, &aux_list, &mut out).unwrap();

    assert!(!limited);
    // Expected steady sample: ((0.2 * 0.5) + 0 (bob muted) + 0.1 (carol) + 0.1 * 0.5 (aux)) * 1.5 = 0.375
    assert!((out[4] - 0.375).abs() < 1e-5, "got {}", out[4]);
    assert!(out[0].is_finite() && out[2].is_finite());
    assert!(rms > 0.3 && peak > 0.35);

    let snap = mixer.snapshot();
    assert_eq!(snap.master_gain, 1.5);
    let alice_ch = snap.channels.iter().find(|c| c.user == alice).unwrap();
    let bob_ch = snap.channels.iter().find(|c| c.user == bob).unwrap();
    let carol_ch = snap.channels.iter().find(|c| c.user == carol).unwrap();
    assert!(alice_ch.speaking && alice_ch.rms > 0.08);
    assert!(!bob_ch.speaking && bob_ch.muted && bob_ch.rms == 0.0);
    assert!(carol_ch.speaking && carol_ch.peak > 0.09);

    // Next frame with no speakers -> speaking transitions to false cleanly.
    mixer.mix_10ms(&[], &[], &mut out).unwrap();
    let snap2 = mixer.snapshot();
    assert!(snap2.channels.iter().all(|c| !c.speaking && c.rms == 0.0));

    // Self-deafen zeroes mixed output including aux tracks.
    mixer.set_self_deafened(true);
    let (d_rms, d_peak, d_lim) = mixer.mix_10ms(&frames, &aux_list, &mut out).unwrap();
    assert_eq!((d_rms, d_peak, d_lim), (0.0, 0.0, false));
    assert!(out.iter().all(|&s| s == 0.0));
}

#[test]
fn mixer_soft_limiter_clamps_overdriven_sum_within_unit_bounds() {
    let mut mixer = MultiSpeakerMixer::new();
    let mut frames = Vec::new();
    for i in 0..4_u32 {
        let user = UserKey::name(format!("spk-{i}")).unwrap();
        let val = if i % 2 == 0 { 0.65 } else { 0.70 };
        frames.push(speaker_frame(
            &user,
            i + 1,
            vec![val; INTERNAL_FRAME_SAMPLES_MONO],
            1,
        ));
    }

    let mut out = [0.0_f32; STEREO_10MS_SAMPLES];
    let (rms, peak, limited) = mixer.mix_10ms(&frames, &[], &mut out).unwrap();
    assert!(limited, "overdriven sum (+2.7) must engage limiter");
    assert!(peak <= 1.0 && peak > 0.85, "peak={peak}");
    assert!(rms > 0.85 && rms <= 1.0, "rms={rms}");
    assert!(
        out.iter()
            .all(|&s| s.is_finite() && (-1.0..=1.0).contains(&s))
    );
}

#[test]
fn limiter_sanitizes_non_finite_values_is_symmetric_and_handles_bad_config() {
    let mut samples = [0.0_f32, -1.5, 1.5, f32::NAN, f32::NEG_INFINITY, 0.5, -0.85];
    let engaged = SoftPeakLimiter::default().process_in_place(&mut samples);
    assert!(engaged);
    assert_eq!(samples[0], 0.0);
    assert_eq!(samples[3], 0.0);
    assert_eq!(samples[4], 0.0);
    assert_eq!(samples[5], 0.5);
    assert_eq!(samples[6], -0.85);
    assert!(samples[1] < -0.85 && samples[1] >= -1.0);
    assert!(samples[2] > 0.85 && samples[2] <= 1.0);
    assert!((samples[1] + samples[2]).abs() < 1e-6);

    let mut edge = [0.85_f32, -0.85, f32::NAN];
    assert!(!SoftPeakLimiter::default().process_in_place(&mut edge));
    assert_eq!(edge, [0.85, -0.85, 0.0]);

    let mut fallback = [1.0_f32];
    let limiter = SoftPeakLimiter::new(f32::NAN, 0.0);
    assert!(limiter.process_in_place(&mut fallback));
    assert!(fallback[0] > 0.85 && fallback[0] <= 1.0);

    let mut custom = [2.0_f32, -2.0];
    assert!(SoftPeakLimiter::new(0.5, 0.75).process_in_place(&mut custom));
    assert!(custom.iter().all(|&s| s.abs() <= 0.75));
}

struct DeafExemptAuxTrack;

impl AuxiliaryAudioTrack for DeafExemptAuxTrack {
    fn track_id(&self) -> &str {
        "deaf-exempt"
    }

    fn gain(&self) -> f32 {
        1.0
    }

    fn is_muted(&self) -> bool {
        false
    }

    fn audible_when_deafened(&self) -> bool {
        true
    }

    fn pull_48khz_stereo(&self, out_interleaved: &mut [f32]) -> usize {
        let len = out_interleaved.len().min(STEREO_10MS_SAMPLES);
        out_interleaved[..len].fill(0.25);
        len
    }
}

#[test]
fn self_deafened_mutes_normal_aux_but_keeps_exempt_ui_tracks() {
    let mut mixer = MultiSpeakerMixer::new();
    mixer.set_self_deafened(true);
    let normal = TestAuxTrack {
        id: "normal",
        gain: 1.0,
        muted: false,
        sample: 0.5,
    };
    let exempt = DeafExemptAuxTrack;
    let tracks: [&dyn AuxiliaryAudioTrack; 2] = [&normal, &exempt];
    let mut out = [0.0_f32; STEREO_10MS_SAMPLES];
    let (rms, peak, _) = mixer.mix_10ms(&[], &tracks, &mut out).unwrap();
    assert!(out.iter().all(|&sample| (sample - 0.25).abs() < 1e-6));
    assert!(rms > 0.2 && peak > 0.2);
}
