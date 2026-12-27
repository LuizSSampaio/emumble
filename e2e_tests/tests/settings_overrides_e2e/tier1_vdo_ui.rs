use std::process::Command;

use emumble_core::ConfigStore;

use crate::support_core::{
    UiDensityKind, UiThemeKind, VdoEncoderKind, VdoPresetKind, audio_settings, make_turn_server,
    repo_root, save_config, set_ui_density, set_ui_settings, set_ui_theme, set_vdo_encoder,
    set_vdo_preset, set_vdo_settings, temp_paths, ui_density, ui_settings, ui_theme, vdo_encoder,
    vdo_preset, vdo_settings,
};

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
    for (theme, density, tray, mute_key, deafen_key, auto_update) in [
        (
            UiThemeKind::Dark,
            UiDensityKind::Compact,
            true,
            Some("Ctrl+M"),
            Some("Ctrl+D"),
            true,
        ),
        (
            UiThemeKind::Light,
            UiDensityKind::Standard,
            false,
            None,
            None,
            false,
        ),
        (
            UiThemeKind::System,
            UiDensityKind::Standard,
            true,
            Some("F9"),
            Some("F10"),
            true,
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
            ui.auto_update = auto_update;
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
        assert_eq!(loaded.auto_update, auto_update);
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
    assert!(!ui_settings(&store).auto_update);
}

#[test]
fn e2e_t1_f17_05_core_built_in_unit_and_persistence_tests_pass() {
    let root = repo_root();
    let persistence_tests = root.join("crates/emumble-core/tests/persistence_tests/main.rs");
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
