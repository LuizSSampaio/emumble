use super::*;

#[test]
fn defaults_and_partial_serde_roundtrip() {
    let def = AudioSettings::default();
    assert_eq!(def.transmission_mode, TransmissionMode::PushToTalk);
    assert_eq!(def.input_device_id, None);
    assert_eq!(def.output_device_id, None);
    assert_eq!(def.ptt_shortcut, None);
    assert_eq!(def.ptt_release_delay_ms, 150);
    assert_eq!(def.vad_threshold_db, -40.0);
    assert_eq!(def.vad_attack_ms, DEFAULT_VAD_ATTACK_MS);
    assert_eq!(def.vad_hold_ms, 250);
    assert!(def.aec_enabled);
    assert!(def.noise_suppression_enabled);
    assert!(def.agc_enabled);
    assert_eq!(def.master_output_gain, 1.0);
    assert_eq!(def.opus_bitrate_bps, 40_000);
    assert_eq!(def.opus_frame_ms, 20);
    assert!(def.opus_vbr);
    def.validate().expect("default audio settings valid");

    // Partial TOML fills missing fields and ignores unknown fields.
    let partial: AudioSettings =
        toml::from_str("transmission_mode = \"vad\"\nopus_frame_ms = 10\nfuture_toggle = true\n")
            .expect("partial audio toml");
    assert_eq!(partial.transmission_mode, TransmissionMode::Vad);
    assert_eq!(partial.opus_frame_ms, 10);
    assert_eq!(partial.master_output_gain, 1.0);
    assert_eq!(partial.vad_attack_ms, DEFAULT_VAD_ATTACK_MS);
    assert!(partial.aec_enabled);
    assert!(partial.opus_vbr);

    let full = AudioSettings {
        input_device_id: Some("mic-usb-1".to_owned()),
        output_device_id: Some("headphones-1".to_owned()),
        transmission_mode: TransmissionMode::Continuous,
        ptt_shortcut: Some("Ctrl+Alt+Space".to_owned()),
        ptt_release_delay_ms: 0,
        vad_threshold_db: 0.0,
        vad_attack_ms: MAX_VAD_ATTACK_MS,
        vad_hold_ms: MAX_VAD_HOLD_MS,
        aec_enabled: false,
        noise_suppression_enabled: false,
        agc_enabled: false,
        master_output_gain: 2.0,
        opus_bitrate_bps: MAX_OPUS_BITRATE_BPS,
        opus_frame_ms: 10,
        opus_vbr: false,
    };
    let toml_text = toml::to_string_pretty(&full).expect("toml ser");
    let decoded_toml: AudioSettings = toml::from_str(&toml_text).expect("toml de");
    assert_eq!(decoded_toml, full);

    let json_text = serde_json::to_string(&full).expect("json ser");
    let decoded_json: AudioSettings = serde_json::from_str(&json_text).expect("json de");
    assert_eq!(decoded_json, full);
}

#[test]
fn validation_rejects_nan_infinity_and_out_of_range_and_clamped_helper() {
    let mut s = AudioSettings::default();
    for bad_gain in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        s.master_output_gain = bad_gain;
        assert!(matches!(s.validate(), Err(EmumbleError::Validation(_))));
        assert!(s.clamped().is_err());
        assert!(clamp_master_output_gain(bad_gain).is_err());
    }
    for bad_gain in [-0.01_f32, 2.01_f32] {
        s.master_output_gain = bad_gain;
        assert!(matches!(s.validate(), Err(EmumbleError::Validation(_))));
    }
    assert_eq!(clamp_master_output_gain(-0.5).expect("clamp low"), 0.0);
    assert_eq!(clamp_master_output_gain(5.0).expect("clamp high"), 2.0);
    s.master_output_gain = 1.0;

    for bad_vad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -96.1, 0.1] {
        s.vad_threshold_db = bad_vad;
        assert!(s.validate().is_err());
    }
    s.vad_threshold_db = -120.0;
    assert_eq!(s.clamped().expect("clamp vad").vad_threshold_db, -96.0);
    s.vad_threshold_db = -40.0;

    s.ptt_release_delay_ms = MAX_PTT_RELEASE_DELAY_MS + 1;
    assert!(s.validate().is_err());
    assert_eq!(
        s.clamped().expect("clamp ptt").ptt_release_delay_ms,
        MAX_PTT_RELEASE_DELAY_MS
    );
    s.ptt_release_delay_ms = 150;

    s.vad_attack_ms = MAX_VAD_ATTACK_MS + 1;
    assert!(s.validate().is_err());
    assert_eq!(
        s.clamped().expect("clamp vad_attack_ms").vad_attack_ms,
        MAX_VAD_ATTACK_MS
    );
    s.vad_attack_ms = DEFAULT_VAD_ATTACK_MS;

    s.vad_hold_ms = MAX_VAD_HOLD_MS + 1;
    assert!(s.validate().is_err());
    s.vad_hold_ms = 250;

    for bad_bitrate in [MIN_OPUS_BITRATE_BPS - 1, MAX_OPUS_BITRATE_BPS + 1] {
        s.opus_bitrate_bps = bad_bitrate;
        assert!(s.validate().is_err());
    }
    s.opus_bitrate_bps = 1_000;
    assert_eq!(
        s.clamped().expect("clamp bitrate").opus_bitrate_bps,
        MIN_OPUS_BITRATE_BPS
    );
    s.opus_bitrate_bps = DEFAULT_OPUS_BITRATE_BPS;

    for bad_frame in [0_u16, 5, 15, 40, 60] {
        s.opus_frame_ms = bad_frame;
        assert!(s.validate().is_err());
        assert!(s.clamped().is_err());
    }
    s.opus_frame_ms = 20;

    for bad_text in ["", "   ", "dev\n1", "dev\0"] {
        s.input_device_id = Some(bad_text.to_owned());
        assert!(s.validate().is_err());
        s.input_device_id = None;
        s.output_device_id = Some(bad_text.to_owned());
        assert!(s.validate().is_err());
        s.output_device_id = None;
        s.ptt_shortcut = Some(bad_text.to_owned());
        assert!(s.validate().is_err());
        s.ptt_shortcut = None;
    }

    // TOML nan / inf / out-of-range rejected on deserialize.
    for bad_toml in [
        "master_output_gain = nan\n",
        "master_output_gain = inf\n",
        "master_output_gain = -inf\n",
        "master_output_gain = 2.5\n",
        "vad_threshold_db = nan\n",
        "vad_attack_ms = 501\n",
        "opus_frame_ms = 15\n",
    ] {
        assert!(
            toml::from_str::<AudioSettings>(bad_toml).is_err(),
            "expected rejection for {bad_toml:?}"
        );
    }
}
