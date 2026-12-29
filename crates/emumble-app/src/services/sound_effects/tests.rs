use super::*;
use emumble_core::events::MumbleServerSnapshot;
use emumble_core::events::{MumbleChannel, MumbleUser};

fn user(session: u32, channel_id: u32) -> MumbleUser {
    MumbleUser {
        session,
        user_id: None,
        name: format!("user-{session}"),
        channel_id,
        self_mute: false,
        self_deaf: false,
        mute: false,
        deaf: false,
        suppress: false,
        priority_speaker: false,
        recording: false,
        comment_html: None,
        comment_spans: Vec::new(),
        cert_hash: None,
    }
}

fn snapshot(own_session: u32, users: Vec<MumbleUser>) -> MumbleServerSnapshot {
    MumbleServerSnapshot {
        own_session,
        config: Default::default(),
        channels: vec![MumbleChannel {
            id: 0,
            parent_id: None,
            name: "Root".to_owned(),
            description_html: None,
            description_spans: Vec::new(),
            links: Vec::new(),
            temporary: false,
            position: 0,
            max_users: 0,
            is_enter_restricted: false,
            can_enter: true,
        }],
        users,
        permissions: Vec::new(),
    }
}

#[test]
fn synthesis_is_bounded_stereo_and_scales_with_volume() {
    for effect in SoundEffect::ALL {
        let samples = synth::synthesize(effect, 1_000);
        assert!(!samples.is_empty(), "{effect:?} must emit samples");
        assert!(samples.len().is_multiple_of(2), "{effect:?} stereo");
        assert!(samples.iter().all(|sample| sample.is_finite()));
        let peak = samples.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
        assert!(peak > 0.05, "{effect:?} too quiet: {peak}");
        assert!(peak < 0.5, "{effect:?} too loud: {peak}");
        let (pairs, _) = samples.as_chunks::<2>();
        for pair in pairs {
            assert!((pair[0] - pair[1]).abs() < 1e-6, "stereo must match");
        }
        assert!(synth::synthesize(effect, 0).is_empty());
        let half = synth::synthesize(effect, 500);
        let half_peak = half.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
        assert!((half_peak * 2.0 - peak).abs() < 0.02);
    }
}

#[test]
fn effects_are_distinct_earcons() {
    let rendered: Vec<(SoundEffect, Vec<f32>)> = SoundEffect::ALL
        .into_iter()
        .map(|effect| (effect, synth::synthesize(effect, 1_000)))
        .collect();
    for (i, (left, a)) in rendered.iter().enumerate() {
        for (right, b) in rendered.iter().skip(i + 1) {
            assert!(
                a.len() != b.len() || a != b,
                "{left:?} and {right:?} must sound different"
            );
        }
    }
}

#[test]
fn cue_tracking_handles_connect_mute_deaf_and_participants() {
    let sounds = SoundEffects::new(SoundSettings::default());
    assert_eq!(
        sounds.cue_for_event(&AppEvent::ConnectionStateChanged(
            ConnectionPhase::Connecting
        )),
        Some(SoundEffect::Connect)
    );
    assert_eq!(
        sounds.cue_for_event(&AppEvent::ConnectionStateChanged(
            ConnectionPhase::Connecting
        )),
        None
    );
    assert_eq!(
        sounds.cue_for_event(&AppEvent::ConnectionStateChanged(
            ConnectionPhase::Connected
        )),
        None
    );
    let baseline = snapshot(1, vec![user(1, 0), user(2, 0)]);
    assert_eq!(
        sounds.cue_for_event(&AppEvent::ServerSynced(baseline)),
        None
    );

    assert_eq!(
        sounds.cue_for_event(&AppEvent::UserUpdated(user(2, 0))),
        None,
        "unchanged user emits no sound"
    );
    assert_eq!(
        sounds.cue_for_event(&AppEvent::UserUpdated(user(2, 5))),
        Some(SoundEffect::UserJoin),
        "channel move emits join cue"
    );
    assert_eq!(
        sounds.cue_for_event(&AppEvent::UserUpdated(user(3, 5))),
        Some(SoundEffect::UserJoin),
        "new remote user emits join cue"
    );
    assert_eq!(
        sounds.cue_for_event(&AppEvent::UserUpdated(user(1, 5))),
        None,
        "own user never emits participant cue"
    );
    assert_eq!(
        sounds.cue_for_event(&AppEvent::UserRemoved {
            session: 3,
            actor: None,
            reason: None,
            ban: false,
        }),
        Some(SoundEffect::UserLeave)
    );
    assert_eq!(
        sounds.cue_for_event(&AppEvent::UserRemoved {
            session: 3,
            actor: None,
            reason: None,
            ban: false,
        }),
        None,
        "duplicate removal emits no sound"
    );
    assert_eq!(
        sounds.cue_for_event(&AppEvent::ConnectionStateChanged(
            ConnectionPhase::Disconnecting
        )),
        None
    );
    assert_eq!(
        sounds.cue_for_event(&AppEvent::ConnectionStateChanged(
            ConnectionPhase::Disconnected
        )),
        Some(SoundEffect::Disconnect)
    );
}

#[test]
fn play_respects_master_per_effect_toggles_and_volume() {
    let sounds = SoundEffects::new(SoundSettings::default());
    assert!(sounds.play(SoundEffect::Connect));
    assert!(sounds.is_playing());
    sounds.clear();
    assert!(!sounds.is_playing());

    sounds.set_settings(SoundSettings {
        enabled: false,
        ..SoundSettings::default()
    });
    assert!(!sounds.play(SoundEffect::Mute));
    assert!(!sounds.is_playing());

    sounds.set_settings(SoundSettings {
        mute: false,
        ..SoundSettings::default()
    });
    assert!(!sounds.play(SoundEffect::Mute));
    assert!(sounds.play(SoundEffect::Connect));

    sounds.set_settings(SoundSettings {
        volume_millis: 0,
        ..SoundSettings::default()
    });
    assert!(!sounds.play(SoundEffect::Connect));
}

#[test]
fn track_drains_queued_samples_then_pads_silence_and_is_deaf_exempt() {
    let sounds = SoundEffects::new(SoundSettings::default());
    assert!(sounds.play(SoundEffect::Connect));
    let track = sounds.track();
    assert!(track.audible_when_deafened());
    let mut out = [1.0_f32; 8];
    let written = track.pull_48khz_stereo(&mut out);
    assert_eq!(written, 8);
    assert!(out.iter().any(|sample| *sample != 0.0));
    let mut drained = Vec::new();
    while sounds.is_playing() {
        let mut chunk = [0.0_f32; 960];
        track.pull_48khz_stereo(&mut chunk);
        drained.extend_from_slice(&chunk);
    }
    assert!(drained.iter().any(|sample| *sample != 0.0));
    let mut silent = [1.0_f32; 4];
    assert_eq!(track.pull_48khz_stereo(&mut silent), 0);
    assert_eq!(silent, [0.0; 4]);
}
