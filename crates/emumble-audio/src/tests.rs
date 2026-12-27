//! Unit tests for `emumble-audio` DTOs, validation, and trait contracts.

mod dsp_mixer;
mod engine_recovery;
mod playback_20ms;
mod stub;

use std::sync::Arc;

use emumble_core::error::EmumbleError;
use emumble_core::ids::UserKey;

use super::{
    AudioCaptureBackend, AudioDeviceDirection, AudioDeviceInfo, AudioDirection, AudioDspParams,
    AudioEngine, AudioEngineState, AudioMeterSnapshot, AudioPlaybackBackend, AudioStreamConfig,
    AudioTransmissionMode, MAX_HOLD_MS, MixerParticipantGain, SampleFormat, StubAudioEngine,
    clamp_finite_gain, current_platform_audio_info, validate_gain,
};

fn assert_send_sync_static<T: Send + Sync + 'static>() {}

#[test]
fn stub_lists_no_devices_and_zero_meters() {
    let engine = StubAudioEngine::new();
    assert!(
        engine
            .list_devices(AudioDirection::Input)
            .expect("stub list_devices returns empty vec")
            .is_empty()
    );
    assert_eq!(engine.meter_snapshot(), AudioMeterSnapshot::default());
}

#[test]
fn stub_mute_returns_audio_error() {
    let engine = StubAudioEngine::new();
    let err = engine
        .set_self_muted(true)
        .expect_err("stub set_self_muted must return Err");
    assert!(matches!(err, EmumbleError::Audio(_)));
}

#[test]
fn audio_direction_alias_matches_device_direction() {
    let input: AudioDirection = AudioDeviceDirection::Input;
    let output: AudioDirection = AudioDirection::Output;
    assert!(matches!(input, AudioDeviceDirection::Input));
    assert!(matches!(output, AudioDirection::Output));

    let info = AudioDeviceInfo {
        id: "mic-0".to_owned(),
        name: "Mic".to_owned(),
        direction: AudioDirection::Input,
        is_default: true,
        sample_rate_hz: 48_000,
        channels: 1,
    };
    assert_eq!(info.direction, AudioDeviceDirection::Input);
}

#[test]
fn traits_are_dyn_compatible_and_send_sync_static() {
    assert_send_sync_static::<StubAudioEngine>();
    assert_send_sync_static::<Box<dyn AudioEngine>>();
    assert_send_sync_static::<Arc<dyn AudioEngine>>();
    assert_send_sync_static::<Box<dyn AudioCaptureBackend>>();
    assert_send_sync_static::<Box<dyn AudioPlaybackBackend>>();

    let engine: Arc<dyn AudioEngine> = Arc::new(StubAudioEngine::new());
    assert_eq!(engine.engine_state(), AudioEngineState::Stopped);
    assert_eq!(engine.backend_info(), current_platform_audio_info());
}

#[test]
fn gain_validation_and_clamping_handle_bounds_and_signed_zero() {
    assert_eq!(validate_gain(0.0).unwrap().to_bits(), 0.0_f32.to_bits());
    assert_eq!(validate_gain(-0.0).unwrap().to_bits(), 0.0_f32.to_bits());
    assert_eq!(validate_gain(0.5).unwrap(), 0.5);
    assert_eq!(validate_gain(1.0).unwrap(), 1.0);
    assert_eq!(validate_gain(2.0).unwrap(), 2.0);
    for bad in [
        -0.001_f32,
        2.001,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        assert!(validate_gain(bad).is_err(), "expected Err for {bad}");
    }

    assert_eq!(clamp_finite_gain(-1.0).unwrap(), 0.0);
    assert_eq!(
        clamp_finite_gain(-0.0).unwrap().to_bits(),
        0.0_f32.to_bits()
    );
    assert_eq!(clamp_finite_gain(5.0).unwrap(), 2.0);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(clamp_finite_gain(bad).is_err(), "expected Err for {bad}");
    }
}

#[test]
fn stream_config_and_sample_format_validation() {
    assert_eq!(SampleFormat::F32.bytes_per_sample(), 4);
    assert_eq!(SampleFormat::I16.bytes_per_sample(), 2);
    assert_eq!(SampleFormat::I32.bytes_per_sample(), 4);

    let capture = AudioStreamConfig::default_capture();
    assert_eq!(capture.sample_rate_hz, 48_000);
    assert_eq!(capture.channels, 1);
    assert_eq!(capture.buffer_frames, 480);
    capture.validate().expect("default capture valid");
    assert!((capture.frame_duration_ms().unwrap() - 10.0).abs() < 1e-4);
    assert_eq!(capture.total_samples_per_buffer().unwrap(), 480);

    let playback = AudioStreamConfig::default_playback();
    assert_eq!(playback.channels, 2);
    playback.validate().expect("default playback valid");
    assert_eq!(playback.total_samples_per_buffer().unwrap(), 960);

    for bad_rate in [0, 7_999, 192_001] {
        let mut cfg = capture.clone();
        cfg.sample_rate_hz = bad_rate;
        assert!(cfg.validate().is_err(), "rate {bad_rate} should fail");
    }
    for bad_ch in [0, 33] {
        let mut cfg = capture.clone();
        cfg.channels = bad_ch;
        assert!(cfg.validate().is_err(), "channels {bad_ch} should fail");
    }
    let mut zero_frames = capture.clone();
    zero_frames.buffer_frames = 0;
    assert!(zero_frames.validate().is_err());

    for bad_id in ["", "   ", "mic\n0", "mic\0"] {
        let mut cfg = capture.clone();
        cfg.device_id = Some(bad_id.to_owned());
        assert!(cfg.validate().is_err(), "device_id {bad_id:?} should fail");
    }

    let mut overflow = capture;
    overflow.buffer_frames = u32::MAX;
    overflow.channels = 2;
    assert!(overflow.total_samples_per_buffer().is_err());
    assert!(overflow.validate().is_err());

    let mut zero_rate = AudioStreamConfig::default_capture();
    zero_rate.sample_rate_hz = 0;
    assert!(zero_rate.frame_duration_ms().is_none());
}

#[test]
fn dsp_params_defaults_and_validation() {
    let params = AudioDspParams::default();
    assert!(params.aec_enabled);
    assert!(params.noise_suppression_enabled);
    assert!(params.agc_enabled);
    assert_eq!(params.transmission_mode, AudioTransmissionMode::PushToTalk);
    assert_eq!(params.vad_threshold_db, -40.0);
    assert_eq!(params.vad_attack_ms, AudioDspParams::DEFAULT_VAD_ATTACK_MS);
    assert_eq!(params.vad_hold_ms, 250);
    assert_eq!(params.ptt_release_delay_ms, 150);
    params.validate().expect("default dsp valid");

    let mut bad_attack = params;
    bad_attack.vad_attack_ms = AudioDspParams::MAX_VAD_ATTACK_MS + 1;
    assert!(bad_attack.validate().is_err());

    for bad_db in [f32::NAN, 1.0, -100.0, f32::NEG_INFINITY] {
        let mut bad = params;
        bad.vad_threshold_db = bad_db;
        assert!(bad.validate().is_err(), "vad {bad_db} should fail");
    }

    let mut bad_hold = params;
    bad_hold.vad_hold_ms = MAX_HOLD_MS + 1;
    assert!(bad_hold.validate().is_err());

    let mut bad_release = params;
    bad_release.ptt_release_delay_ms = MAX_HOLD_MS + 1;
    assert!(bad_release.validate().is_err());
}

#[test]
fn mixer_participant_gain_uses_user_key() {
    let by_hash = UserKey::cert_hash("AABBCCDD").expect("valid cert hash");
    let entry = MixerParticipantGain::new(by_hash.clone(), -0.0, true).expect("valid gain");
    assert_eq!(entry.user, by_hash);
    assert_eq!(entry.gain.to_bits(), 0.0_f32.to_bits());
    assert!(entry.muted);
    entry.validate().expect("valid entry");

    let by_name = UserKey::name("alice").expect("valid name");
    assert!(MixerParticipantGain::new(by_name, 2.5, false).is_err());
}
