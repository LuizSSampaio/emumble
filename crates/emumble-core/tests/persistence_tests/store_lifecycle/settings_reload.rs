use std::path::Path;

use emumble_core::config::{
    AudioSettings, TransmissionMode, TurnServerConfig, UiDensity, UiSettings, UiTheme,
    UserLocalOverride, VdoEncoderPreference, VdoPreset, VdoSettings, clamp_master_output_gain,
};
use emumble_core::{AppPaths, ConfigStore, IdentityId, ServerId, UserKey, UserOverrideKey};

use crate::helpers::SHA1_A;
#[cfg(unix)]
use crate::helpers::unix_mode;

pub(super) fn exercise_settings_and_reload(
    mut store: ConfigStore,
    paths: &AppPaths,
    id_pem: &IdentityId,
    id_p12: &IdentityId,
    p12_bytes: &[u8],
    pem_path: &Path,
) {
    // F15: Audio settings + NaN/range rejection.
    let mut audio = AudioSettings {
        input_device_id: Some("mic-1".to_owned()),
        output_device_id: Some("out-1".to_owned()),
        transmission_mode: TransmissionMode::Continuous,
        ptt_shortcut: Some("Mouse4".to_owned()),
        ptt_release_delay_ms: 200,
        vad_threshold_db: -35.5,
        vad_attack_ms: 40,
        vad_hold_ms: 300,
        aec_enabled: false,
        noise_suppression_enabled: true,
        agc_enabled: false,
        master_output_gain: 1.5,
        opus_bitrate_bps: 64_000,
        opus_frame_ms: 10,
        opus_vbr: false,
    };
    store.set_audio_settings(audio.clone()).expect("set audio");

    audio.master_output_gain = f32::NAN;
    assert!(store.set_audio_settings(audio.clone()).is_err());
    audio.master_output_gain = 2.5;
    assert!(store.set_audio_settings(audio.clone()).is_err());
    assert_eq!(store.audio_settings().master_output_gain, 1.5);
    assert_eq!(clamp_master_output_gain(2.5).expect("clamp"), 2.0);
    assert!(clamp_master_output_gain(f32::NAN).is_err());

    // F16: Per-user overrides + NaN/range rejection.
    let ov_srv = ServerId::parse("srv-ov").expect("srv ov");
    let ov_cert = UserOverrideKey::new(
        ov_srv.clone(),
        UserKey::cert_hash(SHA1_A).expect("cert hash"),
    );
    let ov_name = UserOverrideKey::new(ov_srv, UserKey::name("Alice").expect("name"));
    assert_eq!(store.effective_user_override(&ov_cert), (1.0, false));
    store
        .set_user_override_values(ov_cert.clone(), 0.75, true)
        .expect("set cert ov");
    store
        .set_user_override(
            ov_name.clone(),
            UserLocalOverride::new(1.8, false).expect("ov"),
        )
        .expect("set name ov");
    assert!(
        store
            .set_user_override_values(ov_cert.clone(), f32::NAN, false)
            .is_err()
    );
    assert!(
        store
            .set_user_override_values(ov_cert.clone(), 2.1, false)
            .is_err()
    );
    assert_eq!(store.effective_user_override(&ov_cert), (0.75, true));

    // F17: VDO.ninja & UI settings + redaction.
    let vdo = VdoSettings {
        signaling_url: "wss://custom.vdo.example/ws".to_owned(),
        preferred_encoder: VdoEncoderPreference::Vaapi,
        include_system_audio: true,
        auto_pause_preview_in_background: false,
        custom_bitrate_kbps: Some(8_000),
        stun_servers: vec!["stun:stun.example.org:3478".to_owned()],
        default_preset: VdoPreset::Custom {
            bitrate_kbps: 5_000,
        },
        turn_servers: vec![
            TurnServerConfig::new(
                "turns:turn.example.org:5349",
                Some("turnuser".to_owned()),
                Some("turn-super-secret".to_owned()),
            )
            .expect("turn"),
        ],
    };
    store.set_vdo_settings(vdo).expect("set vdo");

    let mut bad_vdo = store.vdo_settings().clone();
    bad_vdo.signaling_url = "https://not-websocket.example.org".to_owned();
    assert!(store.set_vdo_settings(bad_vdo).is_err());

    let ui = UiSettings {
        theme: UiTheme::System,
        color_scheme: Some("ocean".to_owned()),
        density: UiDensity::Compact,
        mute_shortcut: Some("Ctrl+M".to_owned()),
        deafen_shortcut: Some("Ctrl+D".to_owned()),
        minimize_to_tray_on_close: true,
        auto_update: true,
        notifications_enabled: true,
        toast_notifications: true,
        show_mumble_session_summary: true,
        show_audio_voice_panel: true,
        show_vdo_debug_panel: true,
        show_advanced_screen_share: true,
        setup_wizard_completed: true,
    };
    store.set_ui_settings(ui).expect("set ui");

    // Full ConfigStore Debug output must redact every secret.
    let store_debug = format!("{store:?}");
    for secret in ["bm-secret-pw", "bm-secret-tok", "turn-super-secret"] {
        assert!(
            !store_debug.contains(secret),
            "ConfigStore Debug leaked {secret}: {store_debug}"
        );
    }

    // Save everything and reload into a fresh ConfigStore instance.
    store.save_all().expect("save_all");
    #[cfg(unix)]
    {
        assert_eq!(unix_mode(&paths.config_file()), 0o600);
        assert_eq!(unix_mode(&paths.bookmarks_file()), 0o600);
    }

    let mut reloaded = ConfigStore::open(paths.clone()).expect("reload");
    assert_eq!(reloaded.app_config(), store.app_config());
    assert_eq!(reloaded.bookmarks(), store.bookmarks());
    assert_eq!(reloaded.trusted_certs(), store.trusted_certs());
    assert_eq!(reloaded.identities(), store.identities());
    assert_eq!(reloaded.user_overrides(), store.user_overrides());
    assert_eq!(reloaded.identity(id_p12).expect("p12").label, "Renamed P12");
    assert_eq!(
        reloaded.read_identity_bytes(id_p12).expect("read p12"),
        p12_bytes
    );

    // Resetting an override and removing an identity persist cleanly across reload.
    reloaded.reset_user_override(&ov_cert).expect("reset ov");
    reloaded.save_user_overrides().expect("save ov");
    reloaded.remove_identity(id_pem).expect("remove pem");
    assert!(!pem_path.exists());

    let final_store = ConfigStore::open(paths.clone()).expect("final reload");
    assert_eq!(final_store.effective_user_override(&ov_cert), (1.0, false));
    assert_eq!(final_store.effective_user_override(&ov_name), (1.8, false));
    assert!(final_store.identity(id_pem).is_none());
    assert_eq!(final_store.identities().len(), 1);
    assert_eq!(final_store.bookmarks().len(), 2);
}
