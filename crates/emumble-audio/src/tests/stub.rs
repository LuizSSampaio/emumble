//! Unit tests for `StubAudioEngine` honesty and platform backend seams.

use emumble_core::error::EmumbleError;
use emumble_core::ids::UserKey;

use crate::{
    AudioDspParams, AudioEngine, AudioEngineState, AudioStreamConfig, DEFAULT_GAIN, StubAudioEngine,
};

#[test]
fn stub_is_honest_and_validates_before_unimplemented() {
    let engine = StubAudioEngine::new();
    assert_eq!(engine.engine_state(), AudioEngineState::Stopped);
    assert!(!engine.capture_status().active);
    assert!(!engine.playback_status().active);
    assert_eq!(engine.mixer_snapshot().master_gain, DEFAULT_GAIN);
    assert!(engine.mixer_snapshot().channels.is_empty());

    let err = engine
        .set_master_gain(f32::NAN)
        .expect_err("NaN must fail validation");
    assert!(matches!(err, EmumbleError::Audio(ref msg) if msg.contains("invalid")));

    let err = engine
        .set_master_gain(1.5)
        .expect_err("valid gain still unimplemented");
    assert!(matches!(err, EmumbleError::Audio(ref msg) if msg.contains("not yet implemented")));

    let user = UserKey::name("bob").expect("valid name");
    let err = engine
        .set_participant_gain(&user, 3.0)
        .expect_err("out of range gain must fail validation");
    assert!(matches!(err, EmumbleError::Audio(ref msg) if msg.contains("invalid")));
    let err = engine
        .set_participant_gain(&user, 1.0)
        .expect_err("valid gain unimplemented");
    assert!(matches!(err, EmumbleError::Audio(ref msg) if msg.contains("not yet implemented")));

    let mut bad_cfg = AudioStreamConfig::default_capture();
    bad_cfg.sample_rate_hz = 0;
    let err = engine
        .start_capture(bad_cfg)
        .expect_err("bad config must fail validation");
    assert!(matches!(err, EmumbleError::Audio(ref msg) if msg.contains("invalid")));
    let err = engine
        .start_capture(AudioStreamConfig::default_capture())
        .expect_err("valid capture unimplemented");
    assert!(matches!(err, EmumbleError::Audio(ref msg) if msg.contains("not yet implemented")));

    let bad_dsp = AudioDspParams {
        vad_threshold_db: 10.0,
        ..Default::default()
    };
    let err = engine
        .configure_dsp(bad_dsp)
        .expect_err("bad dsp must fail validation");
    assert!(matches!(err, EmumbleError::Audio(ref msg) if msg.contains("invalid")));

    let bad_attack_dsp = AudioDspParams {
        vad_attack_ms: AudioDspParams::MAX_VAD_ATTACK_MS + 1,
        ..Default::default()
    };
    let err = engine
        .configure_dsp(bad_attack_dsp)
        .expect_err("bad vad_attack_ms must fail validation");
    assert!(matches!(err, EmumbleError::Audio(ref msg) if msg.contains("invalid")));

    assert!(matches!(
        engine.set_self_deafened(true).unwrap_err(),
        EmumbleError::Audio(_)
    ));
    assert!(matches!(
        engine.set_participant_muted(&user, true).unwrap_err(),
        EmumbleError::Audio(_)
    ));
    assert!(matches!(
        engine.set_ptt_active(true).unwrap_err(),
        EmumbleError::Audio(_)
    ));
    assert!(matches!(
        engine.stop_capture().unwrap_err(),
        EmumbleError::Audio(_)
    ));
    assert!(matches!(
        engine
            .start_playback(AudioStreamConfig::default_playback())
            .unwrap_err(),
        EmumbleError::Audio(_)
    ));
    assert!(matches!(
        engine.stop_playback().unwrap_err(),
        EmumbleError::Audio(_)
    ));
}

#[cfg(target_os = "linux")]
#[test]
fn linux_platform_audio_seam_validates_and_is_dyn_compatible() {
    use crate::{
        AudioBackendKind, AudioCaptureBackend, AudioPlaybackBackend, current_platform_audio_info,
        platform,
    };

    let info = current_platform_audio_info();
    assert_eq!(info.os, "linux");
    assert_eq!(info.primary_backend, AudioBackendKind::PipeWire);
    assert_eq!(
        info.fallback_backends,
        &[AudioBackendKind::PulseAudio, AudioBackendKind::Alsa]
    );
    assert_eq!(platform::linux::LinuxAudioApi::PRIORITY_ORDER.len(), 3);

    let backend = platform::linux::LinuxAudioBackend::new(
        platform::linux::LinuxAudioBackendConfig::default(),
    );
    assert_eq!(backend.config().app_name, "emumble");
    let capture: &dyn AudioCaptureBackend = &backend;
    let playback: &dyn AudioPlaybackBackend = &backend;
    assert_eq!(capture.backend_kind(), AudioBackendKind::PipeWire);
    assert_eq!(playback.backend_kind(), AudioBackendKind::PipeWire);

    let mut bad_stream = AudioStreamConfig::default_capture();
    bad_stream.channels = 0;
    let err = capture.open_capture(&bad_stream).unwrap_err();
    assert!(matches!(err, EmumbleError::Audio(ref msg) if msg.contains("invalid")));
    let err = capture
        .open_capture(&AudioStreamConfig::default_capture())
        .unwrap_err();
    assert!(matches!(err, EmumbleError::Audio(ref msg) if msg.contains("not yet implemented")));
    assert!(matches!(
        capture.enumerate_input_devices().unwrap_err(),
        EmumbleError::Audio(_)
    ));
    assert!(matches!(
        capture.close_capture().unwrap_err(),
        EmumbleError::Audio(_)
    ));
    assert!(matches!(
        playback
            .open_playback(&AudioStreamConfig::default_playback())
            .unwrap_err(),
        EmumbleError::Audio(_)
    ));
    assert!(matches!(
        playback.enumerate_output_devices().unwrap_err(),
        EmumbleError::Audio(_)
    ));
    assert!(matches!(
        playback.close_playback().unwrap_err(),
        EmumbleError::Audio(_)
    ));
}
