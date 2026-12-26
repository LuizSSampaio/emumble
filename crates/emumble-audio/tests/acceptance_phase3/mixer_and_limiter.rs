//! Black-box acceptance tests for multi-speaker mixer, aux tracks, limiter, and metering (Issue #6).

use std::sync::Arc;
use std::time::{Duration, Instant};

use emumble_audio::{
    AudioEngine, AudioStreamConfig, AuxiliaryAudioTrack, INTERNAL_FRAME_SAMPLES_MONO,
    LiveAudioEngine, MockAudioHal, MultiSpeakerMixer, STEREO_10MS_SAMPLES, SpeakerAudioFrame,
    VoicePlaybackSource,
};
use emumble_core::ids::UserKey;

use crate::helpers::{ConstantAuxTrack, TelemetryRecorder, wait_until};

fn speaker_frame(name: &str, session_id: u32, val: f32) -> SpeakerAudioFrame {
    SpeakerAudioFrame {
        user: UserKey::name(name).expect("valid user"),
        session_id,
        pcm_48khz: vec![val; INTERNAL_FRAME_SAMPLES_MONO],
        channels: 1,
    }
}

#[test]
fn mixes_four_speakers_and_aux_track_with_per_user_and_master_gains() {
    let mut mixer = MultiSpeakerMixer::new();
    let alice = UserKey::name("alice").unwrap();
    let bob = UserKey::name("bob").unwrap();
    let carol = UserKey::name("carol").unwrap();
    let dave = UserKey::name("dave").unwrap();

    assert!(mixer.set_participant_gain(&alice, -0.01).is_err());
    assert!(mixer.set_participant_gain(&alice, 2.01).is_err());
    assert!(mixer.set_master_gain(f32::NAN).is_err());
    assert!(mixer.set_master_gain(2.5).is_err());

    mixer.set_participant_gain(&alice, 0.5).unwrap();
    mixer.set_participant_gain(&bob, 1.5).unwrap();
    mixer.set_participant_muted(&carol, true);
    mixer.set_participant_gain(&dave, 0.0).unwrap();
    mixer.set_master_gain(1.25).unwrap();

    let aux = ConstantAuxTrack::new("vdo-screen", 0.1, 1.0);
    let aux_refs: [&dyn AuxiliaryAudioTrack; 1] = [&aux];
    let frames = vec![
        speaker_frame("alice", 1, 0.2),
        speaker_frame("bob", 2, 0.1),
        speaker_frame("carol", 3, 0.4),
        speaker_frame("dave", 4, 0.5),
    ];

    let mut out = vec![0.0_f32; STEREO_10MS_SAMPLES];
    let (rms, peak, limiter_engaged) = mixer.mix_10ms(&frames, &aux_refs, &mut out).unwrap();

    // Expected sum before master gain: 0.2*0.5 + 0.1*1.5 + 0.0 (muted) + 0.0 (gain 0) + 0.1 (aux) = 0.35
    // After master_gain 1.25 => 0.4375 (below soft limiter threshold).
    let expected = 0.4375_f32;
    assert!(!limiter_engaged);
    assert!((out[0] - expected).abs() < 1e-4, "left={}", out[0]);
    assert!((out[1] - expected).abs() < 1e-4, "right={}", out[1]);
    assert!((rms - expected).abs() < 1e-4);
    assert!((peak - expected).abs() < 1e-4);

    let snap = mixer.snapshot();
    assert_eq!(snap.master_gain, 1.25);
    let find = |u: &UserKey| snap.channels.iter().find(|c| &c.user == u).unwrap();
    assert!(find(&alice).speaking);
    assert!(find(&bob).speaking);
    assert!(!find(&carol).speaking && find(&carol).muted);
    assert!(!find(&dave).speaking);

    // Muting aux track removes its 0.1 contribution.
    aux.set_muted(true);
    let (_, _, _) = mixer.mix_10ms(&frames, &aux_refs, &mut out).unwrap();
    assert!((out[0] - (0.25 * 1.25)).abs() < 1e-4);
}

#[test]
fn soft_peak_limiter_clamps_overdrive_strictly_within_unit_bounds() {
    let mut mixer = MultiSpeakerMixer::new();
    mixer.set_master_gain(2.0).unwrap();

    let frames = vec![
        speaker_frame("spk1", 1, 0.8),
        speaker_frame("spk2", 2, 0.7),
        speaker_frame("spk3", 3, 0.6),
    ];
    let mut out = vec![0.0_f32; STEREO_10MS_SAMPLES];
    let (rms, peak, limiter_engaged) = mixer.mix_10ms(&frames, &[], &mut out).unwrap();

    assert!(limiter_engaged);
    assert!(rms > 0.8 && peak <= 1.0);
    assert!(
        out.iter()
            .all(|&s| s.is_finite() && (-1.0..=1.0).contains(&s)),
        "all limited samples must stay finite and within [-1.0, 1.0]"
    );

    // Non-finite samples in input frames must be sanitized rather than poisoning output.
    let poisoned = vec![SpeakerAudioFrame {
        user: UserKey::name("poison").unwrap(),
        session_id: 9,
        pcm_48khz: vec![f32::NAN; INTERNAL_FRAME_SAMPLES_MONO],
        channels: 1,
    }];
    mixer.set_master_gain(1.0).unwrap();
    let (p_rms, p_peak, _) = mixer.mix_10ms(&poisoned, &[], &mut out).unwrap();
    assert_eq!(p_rms, 0.0);
    assert_eq!(p_peak, 0.0);
    assert!(out.iter().all(|&s| s == 0.0));
}

#[test]
fn self_deafen_silences_speakers_and_aux_tracks_and_speaking_state_decays() {
    let mut mixer = MultiSpeakerMixer::new();
    let alice = UserKey::name("alice").unwrap();
    let aux = ConstantAuxTrack::new("vdo", 0.3, 1.0);
    let aux_refs: [&dyn AuxiliaryAudioTrack; 1] = [&aux];
    let frames = vec![speaker_frame("alice", 1, 0.4)];
    let mut out = vec![0.0_f32; STEREO_10MS_SAMPLES];

    // First mix normally so `alice` is registered and speaking.
    let (rms_active, _, _) = mixer.mix_10ms(&frames, &[], &mut out).unwrap();
    assert!(rms_active > 0.3);
    assert!(
        mixer
            .snapshot()
            .channels
            .iter()
            .find(|c| c.user == alice)
            .unwrap()
            .speaking
    );

    // Self-deafen hard-silences speakers + aux tracks and clears speaking state.
    mixer.set_self_muted(true);
    mixer.set_self_deafened(true);
    let (rms, peak, engaged) = mixer.mix_10ms(&frames, &aux_refs, &mut out).unwrap();
    assert_eq!((rms, peak, engaged), (0.0, 0.0, false));
    assert!(out.iter().all(|&s| s == 0.0));
    let snap = mixer.snapshot();
    assert!(snap.self_muted && snap.self_deafened);
    assert!(
        !snap
            .channels
            .iter()
            .find(|c| c.user == alice)
            .unwrap()
            .speaking
    );

    // Undeafen -> speaking becomes true; next silent frame -> speaking clears.
    mixer.set_self_deafened(false);
    let (rms_resumed, _, _) = mixer.mix_10ms(&frames, &[], &mut out).unwrap();
    assert!(rms_resumed > 0.3);
    assert!(
        mixer
            .snapshot()
            .channels
            .iter()
            .find(|c| c.user == alice)
            .unwrap()
            .speaking
    );

    let (rms_idle, _, _) = mixer.mix_10ms(&[], &[], &mut out).unwrap();
    assert_eq!(rms_idle, 0.0);
    assert!(
        !mixer
            .snapshot()
            .channels
            .iter()
            .find(|c| c.user == alice)
            .unwrap()
            .speaking
    );
}

struct MultiSpeakerSource;
impl VoicePlaybackSource for MultiSpeakerSource {
    fn pull_frames(&self, out: &mut Vec<SpeakerAudioFrame>, _now: Instant) {
        out.push(speaker_frame("s1", 1, 0.45));
        out.push(speaker_frame("s2", 2, 0.45));
        out.push(speaker_frame("s3", 3, 0.45));
    }
}

#[test]
fn live_engine_publishes_mixer_and_meter_telemetry_under_load() {
    let hal = Arc::new(MockAudioHal::new());
    let telemetry = Arc::new(TelemetryRecorder::default());
    let engine = LiveAudioEngine::with_hal(hal)
        .with_playback_source(Arc::new(MultiSpeakerSource))
        .with_telemetry_listener(telemetry.clone());

    engine.set_master_gain(1.5).unwrap();
    engine
        .start_playback(AudioStreamConfig::default_playback())
        .unwrap();

    assert!(wait_until(Duration::from_millis(600), || {
        let m = engine.meter_snapshot();
        let mix = engine.mixer_snapshot();
        m.output_rms > 0.4 && mix.limiter_engaged && mix.channels.len() == 3
    }));

    let mix = engine.mixer_snapshot();
    assert!(mix.channels.iter().all(|c| c.speaking && c.rms > 0.4));
    assert!(
        telemetry
            .meter_events
            .load(std::sync::atomic::Ordering::Relaxed)
            >= 1
    );

    engine.set_self_deafened(true).unwrap();
    assert!(wait_until(Duration::from_millis(400), || {
        engine.meter_snapshot().output_rms == 0.0
    }));
    engine.stop_playback().unwrap();
}
