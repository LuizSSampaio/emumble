use super::*;
use crate::config::{AudioSettings, TransmissionMode};
use crate::error::EmumbleError;
use crate::ids::UserKey;

fn assert_eq_serde_bounds<T>()
where
    T: Clone + Eq + serde::Serialize + for<'de> serde::Deserialize<'de>,
{
}

#[test]
fn audio_dto_types_implement_eq_and_serde() {
    assert_eq_serde_bounds::<AudioDeviceDirectionDto>();
    assert_eq_serde_bounds::<AudioDeviceDto>();
    assert_eq_serde_bounds::<AudioMeterDto>();
    assert_eq_serde_bounds::<SpeakerLevelDto>();
    assert_eq_serde_bounds::<AudioMixerTelemetryDto>();
    assert_eq_serde_bounds::<PttRegistrationStatusDto>();
    assert_eq_serde_bounds::<AudioEngineHealthDto>();
    assert_eq_serde_bounds::<AudioSettingsUpdateDto>();
    assert_eq_serde_bounds::<BackendCommand>();
    assert_eq_serde_bounds::<AppEvent>();
}

#[test]
fn audio_meter_quantization_clamps_and_computes_dbfs() {
    let def = AudioMeterDto::default();
    assert_eq!(def.input_rms_bp, 0);
    assert_eq!(def.input_dbfs_centi, -9_600);
    assert!((def.input_dbfs() - (-96.0)).abs() < f32::EPSILON);

    let active = AudioMeterDto::from_linear(0.01, 0.5, 0.25, 1.0, true, true, false, false);
    assert_eq!(active.input_rms_bp, 100);
    assert_eq!(active.input_peak_bp, 5_000);
    assert_eq!(active.output_rms_bp, 2_500);
    assert_eq!(active.output_peak_bp, 10_000);
    assert_eq!(active.input_dbfs_centi, -4_000);
    assert!((active.input_rms() - 0.01).abs() < 1e-4);
    assert!((active.input_peak() - 0.5).abs() < 1e-4);
    assert!((active.output_rms() - 0.25).abs() < 1e-4);
    assert!((active.output_peak() - 1.0).abs() < 1e-4);
    assert!((active.input_dbfs() - (-40.0)).abs() < 1e-2);
    assert!(active.transmitting);
    assert!(active.vad_open);
    assert!(!active.ptt_active);
    assert!(!active.limiter_engaged);

    // Non-finite and out-of-range inputs are sanitized cleanly.
    let clamped = AudioMeterDto::from_linear(
        f32::NAN,
        1.75,
        -0.5,
        f32::INFINITY,
        false,
        false,
        true,
        true,
    );
    assert_eq!(clamped.input_rms_bp, 0);
    assert_eq!(clamped.input_peak_bp, 10_000);
    assert_eq!(clamped.output_rms_bp, 0);
    assert_eq!(clamped.output_peak_bp, 0);
    assert_eq!(clamped.input_dbfs_centi, -9_600);
    assert!(clamped.ptt_active);
    assert!(clamped.limiter_engaged);
}

#[test]
fn audio_settings_update_dto_roundtrip_and_validation() {
    let settings = AudioSettings {
        input_device_id: Some("mic-1".to_owned()),
        output_device_id: Some("spk-1".to_owned()),
        transmission_mode: TransmissionMode::Vad,
        ptt_shortcut: Some("F13".to_owned()),
        ptt_release_delay_ms: 120,
        vad_threshold_db: -36.25,
        vad_attack_ms: 30,
        vad_hold_ms: 280,
        aec_enabled: true,
        noise_suppression_enabled: false,
        agc_enabled: true,
        master_output_gain: 1.35,
        opus_bitrate_bps: 48_000,
        opus_frame_ms: 10,
        opus_vbr: false,
    };

    let dto = AudioSettingsUpdateDto::try_from(&settings).expect("settings to dto");
    assert_eq!(dto.vad_threshold_centi_db, -3_625);
    assert_eq!(dto.vad_attack_ms, 30);
    assert_eq!(dto.master_output_gain_millis, 1_350);

    let roundtrip = dto.to_audio_settings().expect("dto to settings");
    assert_eq!(roundtrip, settings);

    let mut bad_settings = settings.clone();
    bad_settings.master_output_gain = f32::NAN;
    assert!(matches!(
        AudioSettingsUpdateDto::try_from(&bad_settings),
        Err(EmumbleError::Validation(_))
    ));

    let mut bad_dto = dto.clone();
    bad_dto.vad_threshold_centi_db = -9_601;
    assert!(bad_dto.to_audio_settings().is_err());

    let mut bad_gain = dto.clone();
    bad_gain.master_output_gain_millis = 2_001;
    assert!(bad_gain.to_audio_settings().is_err());

    let mut bad_attack = dto;
    bad_attack.vad_attack_ms = 501;
    assert!(bad_attack.to_audio_settings().is_err());
}

#[test]
fn audio_commands_and_events_roundtrip_serde_and_debug() {
    let user = UserKey::name("Alice").expect("valid user key");
    let cmds = [
        BackendCommand::RefreshAudioDevices,
        BackendCommand::ApplyAudioSettings(AudioSettingsUpdateDto::default()),
        BackendCommand::SetMasterOutputGainMillis(1_250),
        BackendCommand::SetParticipantGainMillis {
            user: user.clone(),
            gain_millis: 800,
        },
        BackendCommand::SetParticipantMuted {
            user: user.clone(),
            muted: true,
        },
        BackendCommand::SetPttActive(true),
        BackendCommand::StartAudioPreview,
        BackendCommand::StopAudioPreview,
    ];

    for cmd in cmds {
        let dbg = format!("{cmd:?}");
        assert!(!dbg.is_empty());
        let json = serde_json::to_string(&cmd).expect("serialize cmd");
        let back: BackendCommand = serde_json::from_str(&json).expect("deserialize cmd");
        assert_eq!(back, cmd);
    }

    let events = [
        AppEvent::AudioDevicesUpdated {
            inputs: vec![AudioDeviceDto {
                id: "in-0".to_owned(),
                name: "USB Mic".to_owned(),
                direction: AudioDeviceDirectionDto::Input,
                is_default: true,
                sample_rate_hz: 48_000,
                channels: 1,
            }],
            outputs: vec![AudioDeviceDto {
                id: "out-0".to_owned(),
                name: "Headphones".to_owned(),
                direction: AudioDeviceDirectionDto::Output,
                is_default: true,
                sample_rate_hz: 48_000,
                channels: 2,
            }],
        },
        AppEvent::AudioMeterUpdated(AudioMeterDto::from_linear(
            0.1, 0.2, 0.3, 0.4, true, false, true, false,
        )),
        AppEvent::AudioMixerUpdated(AudioMixerTelemetryDto {
            master_gain_millis: 1_000,
            self_muted: false,
            self_deafened: false,
            limiter_engaged: false,
            speakers: vec![SpeakerLevelDto {
                user,
                gain_millis: 1_000,
                muted: false,
                speaking: true,
                rms_bp: 500,
                peak_bp: 1_200,
            }],
        }),
        AppEvent::AudioHealthUpdated(AudioEngineHealthDto {
            running: true,
            degraded: false,
            active_input_device: Some("in-0".to_owned()),
            active_output_device: Some("out-0".to_owned()),
            capture_active: true,
            playback_active: true,
            underrun_count: 1,
            overrun_count: 2,
            last_error: None,
        }),
        AppEvent::PttStatusChanged(PttRegistrationStatusDto::Unbound),
        AppEvent::PttStatusChanged(PttRegistrationStatusDto::PendingPortal {
            shortcut: "Space".to_owned(),
        }),
        AppEvent::PttStatusChanged(PttRegistrationStatusDto::Active {
            shortcut: "F13".to_owned(),
            global: true,
        }),
        AppEvent::PttStatusChanged(PttRegistrationStatusDto::PortalUnsupported {
            shortcut: "Space".to_owned(),
            reason: "no portal".to_owned(),
        }),
        AppEvent::PttStatusChanged(PttRegistrationStatusDto::PortalDenied {
            shortcut: "Space".to_owned(),
            reason: "denied".to_owned(),
        }),
        AppEvent::PttStatusChanged(PttRegistrationStatusDto::Error {
            shortcut: "BadKey".to_owned(),
            reason: "invalid".to_owned(),
        }),
    ];

    for ev in events {
        let dbg = format!("{ev:?}");
        assert!(!dbg.is_empty());
        let json = serde_json::to_string(&ev).expect("serialize ev");
        let back: AppEvent = serde_json::from_str(&json).expect("deserialize ev");
        assert_eq!(back, ev);
    }
}
