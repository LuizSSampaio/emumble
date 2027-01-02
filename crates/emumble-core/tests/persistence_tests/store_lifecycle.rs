#[cfg(unix)]
use std::fs;
use std::path::{Path, PathBuf};

use emumble_core::config::{
    AudioSettings, ClientIdentityMeta, IdentityFormat, IdentityImportRequest, IdentityMaterial,
    ServerBookmark, TofuLookup, TransmissionMode, TrustedServerCert, TurnServerConfig, UiDensity,
    UiSettings, UiTheme, UserLocalOverride, VdoEncoderPreference, VdoPreset, VdoSettings,
    clamp_master_output_gain, compute_fingerprints, normalize_sha1_hex, normalize_sha256_hex,
};
use emumble_core::{
    AppConfig, AppPaths, ConfigStore, IdentityId, ServerEndpointKey, ServerId, UserKey,
    UserOverrideKey,
};

#[cfg(unix)]
use crate::helpers::unix_mode;
use crate::helpers::{SHA1_A, SHA256_A, SHA256_B, colon_upper, temp_host_paths};

#[test]
fn f12_to_f17_full_config_store_lifecycle_security_and_reload() {
    let (_dir, paths) = temp_host_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open empty store");

    assert!(!paths.config_file().exists());
    assert_eq!(store.app_config(), &AppConfig::default());
    assert!(store.bookmarks().is_empty());
    assert!(store.trusted_certs().is_empty());
    assert!(store.identities().is_empty());
    assert!(store.user_overrides().is_empty());

    let mut bm1 = ServerBookmark::new("Primary", "voice.example.org", "alice").expect("bm1");
    bm1.password = Some("bm-secret-pw".to_owned());
    bm1.access_tokens = vec!["bm-secret-tok".to_owned()];
    bm1.auto_connect = true;
    bm1.last_channel = Some(vec!["Root".to_owned(), "Squad".to_owned()]);
    let bm2 = ServerBookmark::new("Backup", "backup.example.org", "alice").expect("bm2");
    let bm3 = ServerBookmark::new("LAN", "127.0.0.1", "bob").expect("bm3");
    let id1 = bm1.id.clone();
    let id2 = bm2.id.clone();
    let id3 = bm3.id.clone();

    store.add_bookmark(bm1).expect("add bm1");
    store.add_bookmark(bm2).expect("add bm2");
    store.add_bookmark(bm3).expect("add bm3");
    store
        .reorder_bookmarks(&[id3.clone(), id1.clone(), id2.clone()])
        .expect("reorder");
    assert_eq!(
        store
            .bookmarks()
            .iter()
            .map(|b| b.id.clone())
            .collect::<Vec<_>>(),
        vec![id3.clone(), id1.clone(), id2.clone()]
    );
    store.move_bookmark(0, 2).expect("move 0->2");
    let removed_bm = store.remove_bookmark(&id3).expect("remove bm3");
    assert_eq!(removed_bm.id, id3);

    let (id_pem, id_p12, p12_bytes, pem_path) = exercise_tofu_and_identities(
        &mut store,
        #[cfg(unix)]
        _dir.path(),
    );

    let mut updated_bm1 = store.bookmark(&id1).expect("bm1").clone();
    updated_bm1.identity_id = Some(id_pem.clone());
    store.update_bookmark(updated_bm1).expect("update bm1");

    exercise_settings_and_reload(store, &paths, &id_pem, &id_p12, &p12_bytes, &pem_path);
}

fn exercise_tofu_and_identities(
    store: &mut ConfigStore,
    #[cfg(unix)] outside_dir: &Path,
) -> (IdentityId, IdentityId, Vec<u8>, PathBuf) {
    assert!(normalize_sha256_hex(&format!("\u{00A0}{SHA256_A}")).is_err());
    assert!(normalize_sha256_hex(&format!("{SHA256_A}\u{00A0}")).is_err());
    assert!(normalize_sha1_hex(&format!("\u{00A0}{SHA1_A}")).is_err());

    let ep = ServerEndpointKey::new("Voice.Example.ORG", 64738).expect("ep");
    assert_eq!(
        store.verify_trusted_cert(&ep, SHA256_A).expect("unknown"),
        TofuLookup::Unknown
    );
    let cert_a = TrustedServerCert::new(
        &colon_upper(SHA256_A),
        Some(SHA1_A),
        Some("CN=voice.example.org".to_owned()),
        Some("CN=Self".to_owned()),
        Some("2026-01-01T00:00:00Z".to_owned()),
        Some("2027-01-01T00:00:00Z".to_owned()),
        1_700_000_000,
    )
    .expect("cert a");
    store
        .trust_server_cert(ep.clone(), cert_a.clone())
        .expect("trust a");

    match store
        .verify_trusted_cert(&ep, &colon_upper(SHA256_A))
        .expect("matched")
    {
        TofuLookup::Matched(updated) => {
            assert_eq!(updated.first_seen_unix, 1_700_000_000);
            assert!(updated.last_seen_unix >= 1_700_000_000);
        }
        other => panic!("expected Matched, got {other:?}"),
    }

    let cert_b =
        TrustedServerCert::new(SHA256_B, None, None, None, None, None, 1_800_000_000).expect("b");
    assert!(matches!(
        store.verify_trusted_cert(&ep, SHA256_B).expect("mismatch"),
        TofuLookup::Mismatch { ref actual_sha256, .. } if actual_sha256 == SHA256_B
    ));
    assert!(store.trust_server_cert(ep.clone(), cert_b.clone()).is_err());
    assert_eq!(
        store.trusted_cert(&ep).expect("still a").sha256_hex,
        SHA256_A
    );

    let old = store
        .replace_trusted_cert(ep.clone(), cert_b)
        .expect("replace")
        .expect("old present");
    assert_eq!(old.sha256_hex, SHA256_A);
    assert_eq!(store.trusted_cert(&ep).expect("now b").sha256_hex, SHA256_B);

    let pem_bytes = b"-----BEGIN PRIVATE KEY-----\nTEST-KEY\n-----END PRIVATE KEY-----\n".to_vec();
    let p12_bytes = b"PKCS12-SECRET-BYTES".to_vec();
    let id_pem = IdentityId::parse("main-pem").expect("id pem");
    let id_p12 = IdentityId::parse("backup-p12").expect("id p12");

    let req_pem = IdentityImportRequest {
        id: id_pem.clone(),
        label: "Main PEM".to_owned(),
        common_name: Some("alice".to_owned()),
        format: IdentityFormat::Pem,
        material: IdentityMaterial::new(pem_bytes.clone(), Some("key-pass".to_owned()))
            .expect("mat"),
        created_at_unix: 1_700_000_123,
    };
    let req_debug = format!("{req_pem:?}");
    assert!(!req_debug.contains("TEST-KEY"));
    assert!(!req_debug.contains("key-pass"));
    assert!(req_debug.contains("[REDACTED]"));

    let meta_pem = store.import_identity(req_pem).expect("import pem");
    let (exp_sha1, exp_sha256) = compute_fingerprints(&pem_bytes);
    assert_eq!(meta_pem.sha1_hex, exp_sha1);
    assert_eq!(meta_pem.sha256_hex, exp_sha256);
    assert!(meta_pem.has_passphrase);

    let pem_path = store.identity_path(&id_pem).expect("pem path");
    assert_eq!(
        store.read_identity_bytes(&id_pem).expect("read pem"),
        pem_bytes
    );
    #[cfg(unix)]
    {
        assert_eq!(unix_mode(&store.paths().certs_dir), 0o700);
        assert_eq!(unix_mode(&pem_path), 0o600);
    }

    let req_p12 = IdentityImportRequest {
        id: id_p12.clone(),
        label: "Backup P12".to_owned(),
        common_name: None,
        format: IdentityFormat::Pkcs12,
        material: IdentityMaterial::new(p12_bytes.clone(), None).expect("mat"),
        created_at_unix: 1_700_000_124,
    };
    store.import_identity(req_p12).expect("import p12");
    store
        .rename_identity(&id_p12, "Renamed P12")
        .expect("rename");

    let reserved_req = IdentityImportRequest {
        id: IdentityId::parse("CON").expect("id"),
        label: "Reserved".to_owned(),
        common_name: None,
        format: IdentityFormat::Pem,
        material: IdentityMaterial::new(b"x".to_vec(), None).expect("mat"),
        created_at_unix: 1,
    };
    assert!(store.import_identity(reserved_req).is_err());

    let escape_meta = ClientIdentityMeta {
        id: IdentityId::parse("escape").expect("escape"),
        label: "Escape".to_owned(),
        common_name: None,
        sha1_hex: exp_sha1.clone(),
        sha256_hex: exp_sha256.clone(),
        format: IdentityFormat::Pem,
        relative_path: PathBuf::from("../escape.pem"),
        created_at_unix: 1,
        has_passphrase: false,
    };
    assert!(store.register_identity(escape_meta).is_err());

    #[cfg(unix)]
    {
        let outside = outside_dir.join("outside.pem");
        fs::write(&outside, b"outside-secret").expect("write outside");
        let symlink_id = IdentityId::parse("sym-id").expect("sym id");
        let symlink_path = store.paths().certs_dir.join("sym-id.pem");
        std::os::unix::fs::symlink(&outside, &symlink_path).expect("symlink");
        let sym_req = IdentityImportRequest {
            id: symlink_id.clone(),
            label: "Symlink".to_owned(),
            common_name: None,
            format: IdentityFormat::Pem,
            material: IdentityMaterial::new(b"abc".to_vec(), None).expect("mat"),
            created_at_unix: 1,
        };
        assert!(store.import_identity(sym_req).is_err());
        fs::remove_file(&symlink_path).expect("cleanup symlink");
    }

    (id_pem, id_p12, p12_bytes, pem_path)
}

fn exercise_settings_and_reload(
    mut store: ConfigStore,
    paths: &AppPaths,
    id_pem: &IdentityId,
    id_p12: &IdentityId,
    p12_bytes: &[u8],
    pem_path: &Path,
) {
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

    let store_debug = format!("{store:?}");
    for secret in ["bm-secret-pw", "bm-secret-tok", "turn-super-secret"] {
        assert!(
            !store_debug.contains(secret),
            "ConfigStore Debug leaked {secret}: {store_debug}"
        );
    }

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
