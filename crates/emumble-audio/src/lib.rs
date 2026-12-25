//! Audio device I/O, multi-speaker mixer, and voice DSP boundary.
//!
//! Phase 1 provides the decoupled trait, DTO, validation, and `target_os` platform seam
//! contracts; concrete device capture/playback, lock-free ring buffers, PTT/VAD, and
//! AEC3/NS/AGC processing land in Phase 3 (`#6`, `#7`).

pub mod platform;
pub mod traits;

use emumble_core::error::EmumbleError;
use emumble_core::ids::UserKey;
use tracing::debug;

pub use platform::{
    AudioBackendKind, AudioCaptureBackend, AudioPlatformInfo, AudioPlaybackBackend,
    current_platform_audio_info,
};
pub use traits::{
    AudioCaptureStatus, AudioDeviceDirection, AudioDeviceInfo, AudioDirection, AudioDspParams,
    AudioEngine, AudioEngineState, AudioError, AudioMeterSnapshot, AudioMixerSnapshot,
    AudioPlaybackStatus, AudioStreamConfig, AudioTransmissionMode, DEFAULT_GAIN, INTERNAL_FRAME_MS,
    INTERNAL_FRAME_SAMPLES_MONO, INTERNAL_SAMPLE_RATE_HZ, MAX_CHANNELS, MAX_GAIN, MAX_HOLD_MS,
    MAX_SAMPLE_RATE_HZ, MAX_VAD_THRESHOLD_DB, MIN_GAIN, MIN_SAMPLE_RATE_HZ, MIN_VAD_THRESHOLD_DB,
    MixerChannelState, MixerParticipantGain, SampleFormat, clamp_finite_gain, validate_channels,
    validate_device_id, validate_gain, validate_hold_ms, validate_sample_rate,
    validate_vad_threshold_db,
};

/// Placeholder audio engine implementation used until Phase 3 backend wiring lands.
#[derive(Debug, Default)]
pub struct StubAudioEngine;

impl StubAudioEngine {
    /// Creates a new stub audio engine.
    pub fn new() -> Self {
        Self
    }
}

impl AudioEngine for StubAudioEngine {
    fn list_devices(
        &self,
        direction: AudioDirection,
    ) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
        debug!(?direction, "stub audio list_devices invoked");
        Ok(Vec::new())
    }

    fn meter_snapshot(&self) -> AudioMeterSnapshot {
        AudioMeterSnapshot::default()
    }

    fn set_self_muted(&self, muted: bool) -> Result<(), EmumbleError> {
        debug!(muted, "stub audio set_self_muted invoked");
        Err(AudioError::Unimplemented("set_self_muted").into())
    }

    fn set_self_deafened(&self, deafened: bool) -> Result<(), EmumbleError> {
        debug!(deafened, "stub audio set_self_deafened invoked");
        Err(AudioError::Unimplemented("set_self_deafened").into())
    }

    fn engine_state(&self) -> AudioEngineState {
        AudioEngineState::Stopped
    }

    fn capture_status(&self) -> AudioCaptureStatus {
        AudioCaptureStatus::default()
    }

    fn playback_status(&self) -> AudioPlaybackStatus {
        AudioPlaybackStatus::default()
    }

    fn mixer_snapshot(&self) -> AudioMixerSnapshot {
        AudioMixerSnapshot::default()
    }

    fn set_master_gain(&self, gain: f32) -> Result<(), EmumbleError> {
        let gain = validate_gain(gain)?;
        debug!(gain, "stub audio set_master_gain invoked");
        Err(AudioError::Unimplemented("set_master_gain").into())
    }

    fn set_participant_gain(&self, user: &UserKey, gain: f32) -> Result<(), EmumbleError> {
        let gain = validate_gain(gain)?;
        debug!(?user, gain, "stub audio set_participant_gain invoked");
        Err(AudioError::Unimplemented("set_participant_gain").into())
    }

    fn set_participant_muted(&self, user: &UserKey, muted: bool) -> Result<(), EmumbleError> {
        debug!(?user, muted, "stub audio set_participant_muted invoked");
        Err(AudioError::Unimplemented("set_participant_muted").into())
    }

    fn set_ptt_active(&self, active: bool) -> Result<(), EmumbleError> {
        debug!(active, "stub audio set_ptt_active invoked");
        Err(AudioError::Unimplemented("set_ptt_active").into())
    }

    fn configure_dsp(&self, params: AudioDspParams) -> Result<(), EmumbleError> {
        params.validate()?;
        debug!(?params, "stub audio configure_dsp invoked");
        Err(AudioError::Unimplemented("configure_dsp").into())
    }

    fn start_capture(&self, config: AudioStreamConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        debug!(?config, "stub audio start_capture invoked");
        Err(AudioError::Unimplemented("start_capture").into())
    }

    fn stop_capture(&self) -> Result<(), EmumbleError> {
        debug!("stub audio stop_capture invoked");
        Err(AudioError::Unimplemented("stop_capture").into())
    }

    fn start_playback(&self, config: AudioStreamConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        debug!(?config, "stub audio start_playback invoked");
        Err(AudioError::Unimplemented("start_playback").into())
    }

    fn stop_playback(&self) -> Result<(), EmumbleError> {
        debug!("stub audio stop_playback invoked");
        Err(AudioError::Unimplemented("stop_playback").into())
    }

    fn backend_info(&self) -> AudioPlatformInfo {
        current_platform_audio_info()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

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
        let output: AudioDeviceDirection = AudioDirection::Output;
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
        assert_eq!(params.vad_hold_ms, 250);
        assert_eq!(params.ptt_release_delay_ms, 150);
        params.validate().expect("default dsp valid");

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
}
