mod support_core;

use std::fs;
use std::process::Command;

use emumble_core::{ConfigStore, EmumbleError, ServerEndpointKey, ServerId};
use support_core::{
    AudioTxMode, IdentityKind, TofuCertInput, UiDensityKind, UiThemeKind, VdoEncoderKind,
    VdoPresetKind, add_bookmark, audio_settings, audio_tx_mode, get_user_override,
    get_user_override_entry, list_identities, make_turn_server, new_bookmark, parse_identity_id,
    remove_doc_keys, remove_user_override, replace_doc_str_field, repo_root, save_all,
    save_bookmarks, save_config, save_user_overrides, set_audio_settings, set_audio_tx_mode,
    set_ui_density, set_ui_settings, set_ui_theme, set_user_override, set_vdo_encoder,
    set_vdo_preset, set_vdo_settings, snapshot_store_files, store_managed_identity, temp_paths,
    tofu_get, tofu_trust_first, ui_density, ui_settings, ui_theme, user_key_cert_hash,
    user_key_name, user_override_key, vdo_encoder, vdo_preset, vdo_settings,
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

#[test]
fn e2e_t1_f16_01_absent_override_yields_default() {
    let (_dir, paths) = temp_paths();
    let store = ConfigStore::open(paths).expect("open");

    let srv = ServerId::new_v4();
    let user = user_key_name("unseen_user").expect("name");
    let key = user_override_key(srv, user);

    assert!(get_user_override_entry(&store, &key).is_none());
    let (vol, muted) = get_user_override(&store, &key);
    assert!((vol - 1.0).abs() < 1e-6);
    assert!(!muted);
}

#[test]
fn e2e_t1_f16_02_cert_hash_override_persists() {
    let (_dir, paths) = temp_paths();
    let srv = ServerId::new_v4();
    let user = user_key_cert_hash("0123456789abcdef0123456789abcdef01234567").expect("hash");
    let key = user_override_key(srv, user);

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, key.clone(), 1.5, true).expect("set override");
        save_user_overrides(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    let (vol, muted) = get_user_override(&reopened, &key);
    assert!((vol - 1.5).abs() < 1e-6);
    assert!(muted);
}

#[test]
fn e2e_t1_f16_03_name_vs_cert_hash_keys_isolated() {
    let (_dir, paths) = temp_paths();
    let srv = ServerId::new_v4();
    let k_name = user_override_key(srv.clone(), user_key_name("guest").expect("name"));
    let k_cert_a = user_override_key(
        srv.clone(),
        user_key_cert_hash("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").expect("hash a"),
    );
    let k_cert_b = user_override_key(
        srv,
        user_key_cert_hash("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb").expect("hash b"),
    );

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, k_name.clone(), 0.4, true).expect("set name");
        set_user_override(&mut store, k_cert_a.clone(), 1.75, false).expect("set cert a");
        save_user_overrides(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    assert_eq!(get_user_override(&reopened, &k_name), (0.4, true));
    assert_eq!(get_user_override(&reopened, &k_cert_a), (1.75, false));
    assert_eq!(get_user_override(&reopened, &k_cert_b), (1.0, false));
}

#[test]
fn e2e_t1_f16_04_multi_server_overrides_isolated() {
    let (_dir, paths) = temp_paths();
    let srv_1 = ServerId::new_v4();
    let srv_2 = ServerId::new_v4();
    let user = user_key_cert_hash("abcdef0123456789").expect("hash");

    let key_1 = user_override_key(srv_1, user.clone());
    let key_2 = user_override_key(srv_2, user);

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, key_1.clone(), 0.25, true).expect("srv 1");
        set_user_override(&mut store, key_2.clone(), 1.9, false).expect("srv 2");
        save_user_overrides(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    let (v1, m1) = get_user_override(&reopened, &key_1);
    let (v2, m2) = get_user_override(&reopened, &key_2);
    assert!((v1 - 0.25).abs() < 1e-6 && m1);
    assert!((v2 - 1.9).abs() < 1e-6 && !m2);
}

#[test]
fn e2e_t1_f16_05_remove_override_reverts_default() {
    let (_dir, paths) = temp_paths();
    let key = user_override_key(ServerId::new_v4(), user_key_name("alice").expect("name"));

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, key.clone(), 0.6, true).expect("set");
        save_user_overrides(&store).expect("save");
    }

    {
        let mut reopened = ConfigStore::open(paths.clone()).expect("reopen");
        assert_eq!(get_user_override(&reopened, &key), (0.6, true));
        remove_user_override(&mut reopened, &key).expect("remove");
        save_user_overrides(&reopened).expect("save after remove");
    }

    let final_store = ConfigStore::open(paths).expect("reopen after remove");
    assert_eq!(get_user_override(&final_store, &key), (1.0, false));
}

#[test]
fn e2e_t1_f17_01_default_vdo_settings_signaling_url() {
    let (_dir, paths) = temp_paths();
    let store = ConfigStore::open(paths).expect("open");
    let vdo = vdo_settings(&store);

    assert_eq!(vdo.signaling_url, "wss://wss.vdo.ninja");
    assert_eq!(vdo_encoder(vdo), VdoEncoderKind::Auto);
    assert!(matches!(
        vdo_preset(vdo),
        VdoPresetKind::P720_30
            | VdoPresetKind::P720_60
            | VdoPresetKind::P1080_30
            | VdoPresetKind::P1080_60
            | VdoPresetKind::Source
            | VdoPresetKind::Custom { .. }
    ));
}

#[test]
fn e2e_t1_f17_02_custom_vdo_settings_round_trip() {
    let presets = [
        VdoPresetKind::P720_30,
        VdoPresetKind::P720_60,
        VdoPresetKind::P1080_30,
        VdoPresetKind::P1080_60,
        VdoPresetKind::Source,
        VdoPresetKind::Custom { bitrate_kbps: 4500 },
    ];
    let encoders = [
        VdoEncoderKind::Auto,
        VdoEncoderKind::Nvenc,
        VdoEncoderKind::Vaapi,
        VdoEncoderKind::Qsv,
        VdoEncoderKind::Amf,
        VdoEncoderKind::MediaFoundation,
        VdoEncoderKind::Software,
    ];

    for (idx, preset) in presets.into_iter().enumerate() {
        let encoder = encoders[idx % encoders.len()];
        let (_dir, paths) = temp_paths();
        {
            let mut store = ConfigStore::open(paths.clone()).expect("open");
            let mut vdo = vdo_settings(&store).clone();
            vdo.signaling_url = "ws://127.0.0.1:8443".to_owned();
            vdo.stun_servers = vec!["stun:stun.l.google.com:19302".to_owned()];
            vdo.turn_servers = vec![make_turn_server(
                "turn:turn.example.org:3478",
                "turn_user",
                "TurnSecretPass",
            )];
            vdo.include_system_audio = idx % 2 == 0;
            set_vdo_preset(&mut vdo, preset.clone());
            set_vdo_encoder(&mut vdo, encoder);
            set_vdo_settings(&mut store, vdo).expect("set vdo");
            save_config(&store).expect("save");
        }

        let reopened = ConfigStore::open(paths).expect("reopen");
        let loaded = vdo_settings(&reopened);
        assert_eq!(loaded.signaling_url, "ws://127.0.0.1:8443");
        assert_eq!(loaded.stun_servers, vec!["stun:stun.l.google.com:19302"]);
        assert_eq!(loaded.turn_servers.len(), 1);
        assert_eq!(loaded.include_system_audio, idx % 2 == 0);
        assert_eq!(vdo_preset(loaded), preset);
        assert_eq!(vdo_encoder(loaded), encoder);
    }
}

#[test]
fn e2e_t1_f17_03_ui_settings_round_trip() {
    for (theme, density, tray, mute_key, deafen_key) in [
        (
            UiThemeKind::Dark,
            UiDensityKind::Compact,
            true,
            Some("Ctrl+M"),
            Some("Ctrl+D"),
        ),
        (
            UiThemeKind::Light,
            UiDensityKind::Standard,
            false,
            None,
            None,
        ),
        (
            UiThemeKind::System,
            UiDensityKind::Standard,
            true,
            Some("F9"),
            Some("F10"),
        ),
    ] {
        let (_dir, paths) = temp_paths();
        {
            let mut store = ConfigStore::open(paths.clone()).expect("open");
            let mut ui = ui_settings(&store).clone();
            set_ui_theme(&mut ui, theme);
            set_ui_density(&mut ui, density);
            ui.minimize_to_tray_on_close = tray;
            ui.mute_shortcut = mute_key.map(str::to_owned);
            ui.deafen_shortcut = deafen_key.map(str::to_owned);
            set_ui_settings(&mut store, ui).expect("set ui");
            save_config(&store).expect("save");
        }

        let reopened = ConfigStore::open(paths).expect("reopen");
        let loaded = ui_settings(&reopened);
        assert_eq!(ui_theme(loaded), theme);
        assert_eq!(ui_density(loaded), density);
        assert_eq!(loaded.minimize_to_tray_on_close, tray);
        assert_eq!(loaded.mute_shortcut.as_deref(), mute_key);
        assert_eq!(loaded.deafen_shortcut.as_deref(), deafen_key);
    }
}

#[test]
fn e2e_t1_f17_04_config_store_open_empty_dir_succeeds() {
    let (_dir, paths) = temp_paths();
    assert!(!paths.config_dir.exists());
    assert!(!paths.data_dir.exists());

    let store =
        ConfigStore::open(paths).expect("opening ConfigStore on brand-new dir must succeed");
    assert_eq!(vdo_settings(&store).signaling_url, "wss://wss.vdo.ninja");
    assert!((audio_settings(&store).master_output_gain - 1.0).abs() < 1e-6);
}

#[test]
fn e2e_t1_f17_05_core_built_in_unit_and_persistence_tests_pass() {
    let root = repo_root();
    let persistence_tests = root.join("crates/emumble-core/tests/persistence_tests.rs");
    assert!(
        persistence_tests.is_file(),
        "expected built-in integration tests at {}",
        persistence_tests.display()
    );

    let cargo_bin = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let root_manifest = root.join("Cargo.toml");
    let root_target = root.join("target");

    let output = Command::new(cargo_bin)
        .args(["test", "--manifest-path"])
        .arg(&root_manifest)
        .args(["-p", "emumble-core"])
        .env("CARGO_TARGET_DIR", &root_target)
        .output()
        .expect("execute cargo test -p emumble-core");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "cargo test -p emumble-core failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );

    let mut total_passed: usize = 0;
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("test result: ok.")
            && let Some(num_str) = rest.split_whitespace().next()
            && let Ok(n) = num_str.parse::<usize>()
        {
            total_passed += n;
        }
    }
    assert!(
        total_passed > 0,
        "expected >0 passing tests in cargo test -p emumble-core, stdout:\n{stdout}"
    );
}

#[test]
fn e2e_t2_f15_01_audio_gain_nan_inf_rejected_or_sanitized() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let (_dir, paths) = temp_paths();
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.master_output_gain = bad;

        let res = set_audio_settings(&mut store, audio);
        let stored = audio_settings(&store).master_output_gain;
        assert!(
            res.is_err() || ((0.0..=2.0).contains(&stored) && stored.is_finite()),
            "gain {bad:?} must be rejected or sanitized to finite 0.0..=2.0, got res={res:?}, stored={stored}"
        );

        if res.is_ok() {
            save_config(&store).expect("save sanitized");
            let reopened = ConfigStore::open(paths).expect("reopen");
            let reloaded = audio_settings(&reopened).master_output_gain;
            assert!((0.0..=2.0).contains(&reloaded) && reloaded.is_finite());
        }
    }
}

#[test]
fn e2e_t2_f15_02_audio_gain_out_of_bounds_clamped_or_rejected() {
    for out_of_range in [-0.5f32, -10.0, 2.01, 5.0] {
        let (_dir, paths) = temp_paths();
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.master_output_gain = out_of_range;

        let res = set_audio_settings(&mut store, audio);
        let v = audio_settings(&store).master_output_gain;
        assert!(
            res.is_err() || ((0.0..=2.0).contains(&v) && v.is_finite()),
            "out-of-range gain {out_of_range} must be rejected or clamped into 0.0..=2.0, got res={res:?}, v={v}"
        );

        if res.is_ok() {
            save_config(&store).expect("save clamped");
            let reopened = ConfigStore::open(paths).expect("reopen");
            let reloaded = audio_settings(&reopened).master_output_gain;
            assert!((0.0..=2.0).contains(&reloaded) && reloaded.is_finite());
        }
    }
}

#[test]
fn e2e_t2_f15_03_vad_threshold_nan_inf_handled() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let (_dir, paths) = temp_paths();
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.vad_threshold_db = bad;

        let res = set_audio_settings(&mut store, audio);
        let stored = audio_settings(&store).vad_threshold_db;
        assert!(
            res.is_err() || stored.is_finite(),
            "vad_threshold_db={bad:?} must be rejected or sanitized to finite, got res={res:?}, stored={stored}"
        );

        if res.is_ok() {
            save_config(&store).expect("save");
            let reopened = ConfigStore::open(paths).expect("reopen");
            assert!(audio_settings(&reopened).vad_threshold_db.is_finite());
        }
    }
}

#[test]
fn e2e_t2_f15_04_invalid_opus_frame_or_bitrate_rejected() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open");

    for bad_frame_ms in [0u16, 15, 999] {
        let mut audio = audio_settings(&store).clone();
        audio.opus_frame_ms = bad_frame_ms;
        let res = set_audio_settings(&mut store, audio);
        assert!(
            matches!(res, Err(EmumbleError::Validation(_))),
            "unsupported opus_frame_ms={bad_frame_ms} must return Err(Validation), got {res:?}"
        );
    }

    let mut zero_bitrate = audio_settings(&store).clone();
    zero_bitrate.opus_bitrate_bps = 0;
    let res = set_audio_settings(&mut store, zero_bitrate);
    assert!(
        matches!(res, Err(EmumbleError::Validation(_))),
        "opus_bitrate_bps=0 must return Err(Validation), got {res:?}"
    );
}

#[test]
fn e2e_t2_f15_05_invalid_transmission_mode_in_file_errors() {
    let (_dir, paths) = temp_paths();
    {
        let store = ConfigStore::open(paths.clone()).expect("open");
        save_config(&store).expect("save");
    }

    replace_doc_str_field(
        &paths.config_file(),
        &["transmission_mode", "mode"],
        "INVALID_TRANSMISSION_MODE_999",
    );

    let err = ConfigStore::open(paths);
    assert!(
        matches!(err, Err(EmumbleError::ConfigParse { .. })),
        "invalid TransmissionMode in persisted file must fail with ConfigParse, got {err:?}"
    );
}

#[test]
fn e2e_t2_f16_01_override_volume_nan_inf_handled() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let (_dir, paths) = temp_paths();
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let key = user_override_key(ServerId::new_v4(), user_key_name("tester").expect("name"));

        let res = set_user_override(&mut store, key.clone(), bad, false);
        let (v, _) = get_user_override(&store, &key);
        assert!(
            res.is_err() || ((0.0..=2.0).contains(&v) && v.is_finite()),
            "override volume {bad:?} must be rejected or sanitized, got res={res:?}, v={v}"
        );

        if res.is_ok() {
            save_user_overrides(&store).expect("save");
            let reopened = ConfigStore::open(paths).expect("reopen");
            let (reloaded, _) = get_user_override(&reopened, &key);
            assert!((0.0..=2.0).contains(&reloaded) && reloaded.is_finite());
        }
    }
}

#[test]
fn e2e_t2_f16_02_override_volume_out_of_bounds_clamped_or_rejected() {
    for out_of_range in [-1.0f32, -0.01, 2.05, 3.0] {
        let (_dir, paths) = temp_paths();
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let key = user_override_key(ServerId::new_v4(), user_key_name("tester").expect("name"));

        let res = set_user_override(&mut store, key.clone(), out_of_range, true);
        let (v, _) = get_user_override(&store, &key);
        assert!(
            res.is_err() || ((0.0..=2.0).contains(&v) && v.is_finite()),
            "override volume {out_of_range} must be rejected or clamped to 0.0..=2.0, got res={res:?}, v={v}"
        );

        if res.is_ok() {
            save_user_overrides(&store).expect("save");
            let reopened = ConfigStore::open(paths).expect("reopen");
            let (reloaded, _) = get_user_override(&reopened, &key);
            assert!((0.0..=2.0).contains(&reloaded) && reloaded.is_finite());
        }
    }
}

#[test]
fn e2e_t2_f16_03_override_boundary_volume_and_mute_independent() {
    let (_dir, paths) = temp_paths();
    let srv = ServerId::new_v4();
    let k_zero_unmuted = user_override_key(srv.clone(), user_key_name("quiet").expect("q"));
    let k_max_muted = user_override_key(srv, user_key_name("loud_muted").expect("l"));

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, k_zero_unmuted.clone(), 0.0, false).expect("0.0 unmuted");
        set_user_override(&mut store, k_max_muted.clone(), 2.0, true).expect("2.0 muted");
        save_user_overrides(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    assert_eq!(get_user_override(&reopened, &k_zero_unmuted), (0.0, false));
    assert_eq!(get_user_override(&reopened, &k_max_muted), (2.0, true));
}

#[test]
fn e2e_t2_f16_04_override_empty_user_key_rejected() {
    assert!(matches!(
        user_key_name(""),
        Err(EmumbleError::Validation(_))
    ));
    assert!(matches!(
        user_key_name("   "),
        Err(EmumbleError::Validation(_))
    ));
    assert!(matches!(
        user_key_cert_hash(""),
        Err(EmumbleError::Validation(_))
    ));
}

#[test]
fn e2e_t2_f16_05_override_cert_hash_case_insensitive_lookup() {
    let (_dir, paths) = temp_paths();
    let srv = ServerId::new_v4();
    let upper = user_override_key(
        srv.clone(),
        user_key_cert_hash("AABBCCDDEEFF00112233445566778899").expect("upper"),
    );
    let lower = user_override_key(
        srv,
        user_key_cert_hash("aabbccddeeff00112233445566778899").expect("lower"),
    );

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, upper, 1.35, true).expect("set upper");
        save_user_overrides(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    let (v, m) = get_user_override(&reopened, &lower);
    assert!((v - 1.35).abs() < 1e-6);
    assert!(m);
}

#[test]
fn e2e_t2_f17_01_vdo_invalid_signaling_url_rejected() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open");

    for bad_url in [
        "",
        "   ",
        "http://vdo.ninja",
        "https://vdo.ninja",
        "ftp://bad",
    ] {
        let mut vdo = vdo_settings(&store).clone();
        vdo.signaling_url = bad_url.to_owned();
        let res = set_vdo_settings(&mut store, vdo);
        assert!(
            matches!(res, Err(EmumbleError::Validation(_))),
            "invalid signaling_url {bad_url:?} must fail validation, got {res:?}"
        );
    }

    for good_url in ["wss://wss.vdo.ninja", "ws://127.0.0.1:8443/signal"] {
        let mut vdo = vdo_settings(&store).clone();
        vdo.signaling_url = good_url.to_owned();
        set_vdo_settings(&mut store, vdo).unwrap_or_else(|e| {
            panic!("valid signaling_url {good_url:?} must succeed, got {e:?}");
        });
    }
}

#[test]
fn e2e_t2_f17_02_vdo_debug_redacts_turn_credentials() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open");

    let secret_cred = "TopSecretTurnCredential!88";
    let mut vdo = vdo_settings(&store).clone();
    vdo.turn_servers = vec![make_turn_server(
        "turn:relay.example.org:3478",
        "relay_user",
        secret_cred,
    )];

    let vdo_dbg = format!("{vdo:?}");
    assert!(
        !vdo_dbg.contains(secret_cred),
        "VdoSettings Debug must redact TURN credential"
    );

    set_vdo_settings(&mut store, vdo).expect("set vdo");
    let store_dbg = format!("{store:?}");
    assert!(
        !store_dbg.contains(secret_cred),
        "ConfigStore Debug must redact TURN credential"
    );
}

#[test]
fn e2e_t2_f17_03_vdo_custom_preset_zero_bitrate_validated() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open");
    let mut vdo = vdo_settings(&store).clone();
    set_vdo_preset(&mut vdo, VdoPresetKind::Custom { bitrate_kbps: 0 });

    match set_vdo_settings(&mut store, vdo) {
        Err(EmumbleError::Validation(_)) => {}
        Ok(()) => {
            save_config(&store).expect("save");
            let reopened = ConfigStore::open(paths).expect("reopen");
            assert!(matches!(
                vdo_preset(vdo_settings(&reopened)),
                VdoPresetKind::Custom { .. }
            ));
        }
        Err(other) => panic!("unexpected error for Custom 0 kbps: {other:?}"),
    }
}

#[test]
fn e2e_t2_f17_04_missing_vdo_or_ui_sections_default() {
    let (_dir, paths) = temp_paths();
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.master_output_gain = 1.15;
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save");
    }

    remove_doc_keys(&paths.config_file(), &["vdo", "ui"]);

    let reopened = ConfigStore::open(paths).expect("reopen with missing vdo/ui sections");
    assert_eq!(vdo_settings(&reopened).signaling_url, "wss://wss.vdo.ninja");
    assert!((audio_settings(&reopened).master_output_gain - 1.15).abs() < 1e-6);
}

#[test]
fn e2e_t2_f17_05_saving_one_domain_leaves_siblings_untouched() {
    let (_dir, paths) = temp_paths();
    let ep = ServerEndpointKey::new("isolated.example.org", 64738).expect("ep");
    let ident_id = parse_identity_id("sibling-cert").expect("id");
    let ovr_key = user_override_key(
        ServerId::new_v4(),
        user_key_name("sibling_user").expect("u"),
    );

    let mut store = ConfigStore::open(paths.clone()).expect("open");
    add_bookmark(
        &mut store,
        new_bookmark("Initial", "init.example.org", "u").expect("bmk"),
    )
    .expect("add bmk");
    tofu_trust_first(
        &mut store,
        ep.clone(),
        TofuCertInput {
            sha256_hex: &"aa".repeat(32),
            sha1_hex: None,
            subject: Some("CN=isolated"),
            issuer: None,
            valid_from: None,
            valid_until: None,
        },
    )
    .expect("trust");
    store_managed_identity(
        &mut store,
        ident_id.clone(),
        "Sibling",
        IdentityKind::Pem,
        b"PEM-BYTES",
        None,
    )
    .expect("add ident");
    set_user_override(&mut store, ovr_key.clone(), 0.75, true).expect("set override");
    save_all(&store).expect("save all");

    let before = snapshot_store_files(&paths);

    // Mutate and save ONLY bookmarks
    add_bookmark(
        &mut store,
        new_bookmark("Second", "second.example.org", "u2").expect("bmk2"),
    )
    .expect("add bmk2");
    save_bookmarks(&store).expect("save bookmarks only");

    let after = snapshot_store_files(&paths);
    assert_ne!(
        before.get(&paths.bookmarks_file()),
        after.get(&paths.bookmarks_file()),
        "bookmarks file should have updated"
    );
    for sibling in [
        paths.config_file(),
        paths.trusted_certs_file(),
        paths.identities_file(),
        paths.user_overrides_file(),
    ] {
        assert_eq!(
            fs::read(&sibling).ok(),
            before.get(&sibling).and_then(|v| v.clone()),
            "sibling store {} must remain byte-for-byte untouched when saving bookmarks",
            sibling.display()
        );
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    assert!(tofu_get(&reopened, &ep).is_some());
    assert_eq!(list_identities(&reopened).len(), 1);
    assert_eq!(get_user_override(&reopened, &ovr_key), (0.75, true));
}
