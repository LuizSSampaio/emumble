use emumble_core::ConfigStore;

use crate::support_core::{
    AudioTxMode, audio_settings, audio_tx_mode, remove_doc_keys, save_config, set_audio_settings,
    set_audio_tx_mode, temp_paths,
};

#[test]
fn e2e_t1_f15_01_default_audio_settings_valid() {
    let (_dir, paths) = temp_paths();
    let store = ConfigStore::open(paths).expect("open");
    let audio = audio_settings(&store);

    assert!((audio.master_output_gain - 1.0).abs() < 1e-6);
    assert!(audio.vad_threshold_db.is_finite());
    assert!(matches!(
        audio_tx_mode(audio),
        AudioTxMode::PushToTalk | AudioTxMode::Vad | AudioTxMode::Continuous
    ));
    assert!(
        audio.opus_frame_ms == 10 || audio.opus_frame_ms == 20,
        "default opus_frame_ms must be 10 or 20, got {}",
        audio.opus_frame_ms
    );
    assert!(audio.opus_bitrate_bps > 0);
}

#[test]
fn e2e_t1_f15_02_transmission_modes_and_ptt_round_trip() {
    for (mode, shortcut, release_ms) in [
        (AudioTxMode::PushToTalk, Some("Ctrl+Shift+M"), 250u32),
        (AudioTxMode::Vad, None, 0u32),
        (AudioTxMode::Continuous, Some("F14"), 500u32),
    ] {
        let (_dir, paths) = temp_paths();
        {
            let mut store = ConfigStore::open(paths.clone()).expect("open");
            let mut audio = audio_settings(&store).clone();
            set_audio_tx_mode(&mut audio, mode);
            audio.ptt_shortcut = shortcut.map(str::to_owned);
            audio.ptt_release_delay_ms = release_ms;
            set_audio_settings(&mut store, audio).expect("set audio");
            save_config(&store).expect("save");
        }

        let reopened = ConfigStore::open(paths).expect("reopen");
        let loaded = audio_settings(&reopened);
        assert_eq!(audio_tx_mode(loaded), mode);
        assert_eq!(loaded.ptt_shortcut.as_deref(), shortcut);
        assert_eq!(loaded.ptt_release_delay_ms, release_ms);
    }
}

#[test]
fn e2e_t1_f15_03_devices_vad_and_dsp_toggles_persist() {
    let (_dir, paths) = temp_paths();
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.input_device_id = Some("alsa_input.usb-mic-0".to_owned());
        audio.output_device_id = Some("alsa_output.headphones-1".to_owned());
        audio.vad_threshold_db = -38.5;
        audio.vad_hold_ms = 350;
        audio.aec_enabled = true;
        audio.noise_suppression_enabled = true;
        audio.agc_enabled = false;
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths.clone()).expect("reopen 1");
    let loaded = audio_settings(&reopened);
    assert_eq!(
        loaded.input_device_id.as_deref(),
        Some("alsa_input.usb-mic-0")
    );
    assert_eq!(
        loaded.output_device_id.as_deref(),
        Some("alsa_output.headphones-1")
    );
    assert!((loaded.vad_threshold_db - (-38.5)).abs() < 1e-5);
    assert_eq!(loaded.vad_hold_ms, 350);
    assert!(loaded.aec_enabled);
    assert!(loaded.noise_suppression_enabled);
    assert!(!loaded.agc_enabled);

    // Clear device IDs back to None and invert DSP toggles
    let mut store2 = reopened;
    let mut cleared = audio_settings(&store2).clone();
    cleared.input_device_id = None;
    cleared.output_device_id = None;
    cleared.aec_enabled = false;
    cleared.noise_suppression_enabled = false;
    cleared.agc_enabled = true;
    set_audio_settings(&mut store2, cleared).expect("update");
    save_config(&store2).expect("save2");
    drop(store2);

    let reopened2 = ConfigStore::open(paths).expect("reopen 2");
    let loaded2 = audio_settings(&reopened2);
    assert_eq!(loaded2.input_device_id, None);
    assert_eq!(loaded2.output_device_id, None);
    assert!(!loaded2.aec_enabled);
    assert!(!loaded2.noise_suppression_enabled);
    assert!(loaded2.agc_enabled);
}

#[test]
fn e2e_t1_f15_04_gain_bounds_and_opus_presets_persist() {
    for (gain, frame_ms, bitrate_bps) in [
        (0.0f32, 10u16, 32_000u32),
        (1.0, 20, 64_000),
        (2.0, 20, 128_000),
    ] {
        let (_dir, paths) = temp_paths();
        {
            let mut store = ConfigStore::open(paths.clone()).expect("open");
            let mut audio = audio_settings(&store).clone();
            audio.master_output_gain = gain;
            audio.opus_frame_ms = frame_ms;
            audio.opus_bitrate_bps = bitrate_bps;
            set_audio_settings(&mut store, audio).expect("set audio");
            save_config(&store).expect("save");
        }

        let reopened = ConfigStore::open(paths).expect("reopen");
        let loaded = audio_settings(&reopened);
        assert!((loaded.master_output_gain - gain).abs() < 1e-6);
        assert_eq!(loaded.opus_frame_ms, frame_ms);
        assert_eq!(loaded.opus_bitrate_bps, bitrate_bps);
    }
}

#[test]
fn e2e_t1_f15_05_partial_audio_settings_serde_default() {
    let (_dir, paths) = temp_paths();
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.ptt_release_delay_ms = 190;
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save");
    }

    remove_doc_keys(
        &paths.config_file(),
        &[
            "opus_frame_ms",
            "opus_bitrate_bps",
            "aec_enabled",
            "noise_suppression_enabled",
            "agc_enabled",
        ],
    );

    let reopened = ConfigStore::open(paths).expect("partial audio must load with defaults");
    let loaded = audio_settings(&reopened);
    assert_eq!(loaded.ptt_release_delay_ms, 190);
    assert!(loaded.opus_frame_ms == 10 || loaded.opus_frame_ms == 20);
    assert!(loaded.opus_bitrate_bps > 0);
}
