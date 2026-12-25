use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;

use emumble_core::config::{
    AudioSettings, ClientIdentityMeta, DEFAULT_MUMBLE_PORT, DEFAULT_VDO_SIGNALING_URL,
    IdentityFormat, IdentityImportRequest, IdentityMaterial, ServerBookmark, TofuLookup,
    TransmissionMode, TrustedServerCert, TurnServerConfig, UiDensity, UiSettings, UiTheme,
    UserLocalOverride, VdoEncoderPreference, VdoPreset, VdoSettings, clamp_master_output_gain,
    compute_fingerprints, normalize_sha1_hex, normalize_sha256_hex,
};
use emumble_core::{
    AppConfig, AppPaths, CURRENT_SCHEMA_VERSION, ConfigStore, EmumbleError, FileSensitivity,
    IdentityId, ServerEndpointKey, ServerId, TargetPlatform, UserKey, UserOverrideKey,
    read_optional_bytes, read_optional_string, write_atomic,
};
use tempfile::TempDir;

const SHA256_A: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const SHA256_B: &str = "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";
const SHA1_A: &str = "0123456789abcdef0123456789abcdef01234567";

fn temp_host_paths() -> (TempDir, AppPaths) {
    let dir = TempDir::new().expect("create temp dir");
    #[cfg(target_os = "windows")]
    let paths = {
        let cfg = dir.path().join("appdata");
        let data = dir.path().join("localappdata");
        AppPaths::resolve_for(TargetPlatform::Windows, |key| match key {
            "APPDATA" => Some(cfg.as_os_str().to_os_string()),
            "LOCALAPPDATA" => Some(data.as_os_str().to_os_string()),
            _ => None,
        })
        .expect("resolve isolated Windows AppPaths")
    };
    #[cfg(not(target_os = "windows"))]
    let paths = {
        let cfg = dir.path().join("xdg_config");
        let data = dir.path().join("xdg_data");
        let state = dir.path().join("xdg_state");
        let home = dir.path().join("home");

        AppPaths::resolve_for(TargetPlatform::Linux, |key| match key {
            "XDG_CONFIG_HOME" => Some(cfg.as_os_str().to_os_string()),
            "XDG_DATA_HOME" => Some(data.as_os_str().to_os_string()),
            "XDG_STATE_HOME" => Some(state.as_os_str().to_os_string()),
            "HOME" => Some(home.as_os_str().to_os_string()),
            _ => None,
        })
        .expect("resolve isolated Linux AppPaths")
    };

    (dir, paths)
}

fn env_from<'a>(
    pairs: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> impl Fn(&str) -> Option<OsString> {
    let map: HashMap<String, OsString> = pairs
        .into_iter()
        .map(|(k, v)| (k.to_owned(), OsString::from(v)))
        .collect();
    move |key| map.get(key).cloned()
}

fn colon_upper(hex: &str) -> String {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| {
            std::str::from_utf8(pair)
                .expect("ascii hex")
                .to_ascii_uppercase()
        })
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(unix)]
fn unix_mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .unwrap_or_else(|e| panic!("stat {} failed: {e}", path.display()))
        .permissions()
        .mode()
        & 0o777
}

#[test]
fn f9_cross_platform_path_resolution_and_pure_separators() {
    let linux = AppPaths::resolve_for(
        TargetPlatform::Linux,
        env_from([
            ("HOME", "/home/alice/"),
            ("XDG_CONFIG_HOME", "relative/cfg"),
            ("XDG_DATA_HOME", ""),
            ("XDG_STATE_HOME", "   "),
        ]),
    )
    .expect("linux fallback");
    assert_eq!(
        linux.config_dir,
        PathBuf::from("/home/alice/.config/emumble")
    );
    assert_eq!(
        linux.data_dir,
        PathBuf::from("/home/alice/.local/share/emumble")
    );
    assert_eq!(
        linux.certs_dir,
        PathBuf::from("/home/alice/.local/share/emumble/certs")
    );
    assert_eq!(
        linux.logs_dir,
        PathBuf::from("/home/alice/.local/state/emumble/logs")
    );
    for dir in [
        &linux.config_dir,
        &linux.data_dir,
        &linux.certs_dir,
        &linux.logs_dir,
    ] {
        let s = dir.to_string_lossy();
        assert!(!s.contains('\\'), "unexpected backslash in {s}");
        assert!(!s.contains("//"), "double slash in {s}");
    }

    let windows = AppPaths::resolve_for(
        TargetPlatform::Windows,
        env_from([
            ("APPDATA", r"C:\Users\alice\AppData\Roaming"),
            ("LOCALAPPDATA", r"C:\Users\alice\AppData\Local"),
        ]),
    )
    .expect("windows resolve");
    assert_eq!(
        windows.config_dir,
        PathBuf::from(r"C:\Users\alice\AppData\Roaming\emumble")
    );
    assert_eq!(
        windows.data_dir,
        PathBuf::from(r"C:\Users\alice\AppData\Local\emumble")
    );
    assert_eq!(
        windows.certs_dir,
        PathBuf::from(r"C:\Users\alice\AppData\Local\emumble\certs")
    );
    assert_eq!(
        windows.logs_dir,
        PathBuf::from(r"C:\Users\alice\AppData\Local\emumble\logs")
    );

    let win_fallback = AppPaths::resolve_for(
        TargetPlatform::Windows,
        env_from([("USERPROFILE", r"D:\Users\bob")]),
    )
    .expect("windows userprofile fallback");
    assert_eq!(
        win_fallback.config_dir,
        PathBuf::from(r"D:\Users\bob\AppData\Roaming\emumble")
    );
    assert_eq!(
        win_fallback.data_dir,
        PathBuf::from(r"D:\Users\bob\AppData\Local\emumble")
    );

    let id = IdentityId::parse("desktop_1").expect("id");
    assert_eq!(
        linux.try_managed_identity_path(&id, ".PEM").expect("ext"),
        linux.certs_dir.join("desktop_1.pem")
    );
    assert!(linux.try_managed_identity_path(&id, "../evil").is_err());
}

#[test]
fn f10_atomic_storage_permissions_and_cleanup() {
    let dir = TempDir::new().expect("tempdir");
    let secret_dir = dir.path().join("restricted");
    let secret_file = secret_dir.join("client.pem");

    assert_eq!(read_optional_bytes(&secret_file).expect("missing"), None);
    assert_eq!(read_optional_string(&secret_file).expect("missing"), None);

    write_atomic(
        &secret_file,
        b"first-long-secret-payload",
        FileSensitivity::Secret,
    )
    .expect("write secret");
    #[cfg(unix)]
    {
        assert_eq!(unix_mode(&secret_dir), 0o700);
        assert_eq!(unix_mode(&secret_file), 0o600);
    }

    write_atomic(&secret_file, b"short", FileSensitivity::Secret).expect("overwrite shorter");
    assert_eq!(
        read_optional_string(&secret_file).expect("read"),
        Some("short".to_owned())
    );

    let entries: Vec<_> = fs::read_dir(&secret_dir)
        .expect("read_dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["client.pem"]);
}

#[test]
fn f11_v0_migration_future_version_and_corrupt_file_preservation() {
    let (_dir, paths) = temp_host_paths();
    fs::create_dir_all(&paths.config_dir).expect("mkdir config");
    fs::create_dir_all(&paths.data_dir).expect("mkdir data");

    // Seed v0 files (missing schema_version) with unknown future fields.
    let v0_config = "[audio]\ntransmission_mode = \"vad\"\nunknown_future = 123\n[vdo]\ninclude_system_audio = true\n[ui]\ntheme = \"light\"\n";
    let v0_bookmarks =
        "[[bookmarks]]\nid = \"srv-v0\"\nhost = \"legacy.example.org\"\nfuture = true\n";
    let v0_tofu = format!(
        "[entries.\"legacy.example.org:64738\"]\nsha256_hex = \"{}\"\n",
        colon_upper(SHA256_A)
    );
    let (sha1, sha256) = compute_fingerprints(b"legacy-cert");
    let v0_identities = format!(
        "[[identities]]\nid = \"legacy-id\"\nlabel = \"Legacy\"\nsha1_hex = \"{sha1}\"\nsha256_hex = \"{sha256}\"\nformat = \"pem\"\nrelative_path = \"legacy-id.pem\"\ncreated_at_unix = 10\n"
    );
    let v0_overrides = "[entries.\"srv-v0:name:Alice\"]\nvolume = 1.25\nmuted = true\n";

    fs::write(paths.config_file(), v0_config).expect("write v0 config");
    fs::write(paths.bookmarks_file(), v0_bookmarks).expect("write v0 bookmarks");
    fs::write(paths.trusted_certs_file(), &v0_tofu).expect("write v0 tofu");
    fs::write(paths.identities_file(), &v0_identities).expect("write v0 identities");
    fs::write(paths.user_overrides_file(), v0_overrides).expect("write v0 overrides");

    // ConfigStore::open migrates in memory read-only without rewriting files on disk.
    let store = ConfigStore::open(paths.clone()).expect("open v0 store");
    assert_eq!(store.app_config().schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        store.audio_settings().transmission_mode,
        TransmissionMode::Vad
    );
    assert_eq!(
        store.vdo_settings().signaling_url,
        DEFAULT_VDO_SIGNALING_URL
    );
    assert!(store.vdo_settings().include_system_audio);
    assert_eq!(store.ui_settings().theme, UiTheme::Light);
    assert_eq!(store.bookmarks().len(), 1);
    assert_eq!(store.bookmarks()[0].port, DEFAULT_MUMBLE_PORT);
    assert_eq!(store.trusted_certs().len(), 1);
    assert_eq!(store.identities().len(), 1);
    assert_eq!(
        store
            .effective_user_override(&"srv-v0:name:Alice".parse::<UserOverrideKey>().expect("key")),
        (1.25, true)
    );
    assert_eq!(
        fs::read_to_string(paths.config_file()).expect("raw config"),
        v0_config
    );

    // Explicitly saving persists schema_version = 1.
    store.save_all().expect("save migrated store");
    for file in [
        paths.config_file(),
        paths.bookmarks_file(),
        paths.trusted_certs_file(),
        paths.identities_file(),
        paths.user_overrides_file(),
    ] {
        let text = fs::read_to_string(&file).expect("read saved");
        assert!(
            text.contains("schema_version = 1"),
            "missing schema_version = 1 in {}:\n{text}",
            file.display()
        );
    }

    // Future schema version returns explicit UnsupportedSchemaVersion without modifying disk.
    let future_toml = "schema_version = 2\n";
    fs::write(paths.config_file(), future_toml).expect("write future");
    let err = ConfigStore::open(paths.clone()).expect_err("future version must fail");
    assert!(matches!(
        err,
        EmumbleError::UnsupportedSchemaVersion {
            found: 2,
            max_supported: CURRENT_SCHEMA_VERSION
        }
    ));
    assert_eq!(
        fs::read_to_string(paths.config_file()).expect("re-read future"),
        future_toml
    );

    // Corrupt file returns ConfigParse without overwriting file or leaking secret values.
    let corrupt_payload = "schema_version = 1\npassword = \"TOP_SECRET_LINE\"\n[[broken\n";
    fs::write(paths.config_file(), corrupt_payload).expect("write corrupt");
    let err = ConfigStore::open(paths.clone()).expect_err("corrupt file must fail");
    match err {
        EmumbleError::ConfigParse { message, .. } => {
            assert!(
                !message.contains("TOP_SECRET_LINE"),
                "leaked secret: {message}"
            );
        }
        other => panic!("expected ConfigParse, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(paths.config_file()).expect("re-read corrupt"),
        corrupt_payload
    );
}

#[test]
fn f12_to_f17_full_config_store_lifecycle_security_and_reload() {
    let (_dir, paths) = temp_host_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open empty store");

    // Verify clean defaults on empty directory (and no files created on open).
    assert!(!paths.config_file().exists());
    assert_eq!(store.app_config(), &AppConfig::default());
    assert!(store.bookmarks().is_empty());
    assert!(store.trusted_certs().is_empty());
    assert!(store.identities().is_empty());
    assert!(store.user_overrides().is_empty());

    // F12: Bookmarks CRUD, reorder, and secret redaction.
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

    // F13: TOFU normalization, boundary NBSP rejection, mismatch non-overwrite, replace.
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

    // Verify matching advances last_seen_unix while preserving first_seen_unix.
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

    // Mismatch never auto-overwrites.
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

    // Explicit replace updates trusted cert.
    let old = store
        .replace_trusted_cert(ep.clone(), cert_b)
        .expect("replace")
        .expect("old present");
    assert_eq!(old.sha256_hex, SHA256_A);
    assert_eq!(store.trusted_cert(&ep).expect("now b").sha256_hex, SHA256_B);

    // F14: Managed identities import, 0o600/0o700 perms, traversal/reserved rejection, remove.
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
        assert_eq!(unix_mode(&paths.certs_dir), 0o700);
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

    // Reserved Windows device name rejected before writing anything to certs_dir.
    let reserved_req = IdentityImportRequest {
        id: IdentityId::parse("CON").expect("id"),
        label: "Reserved".to_owned(),
        common_name: None,
        format: IdentityFormat::Pem,
        material: IdentityMaterial::new(b"x".to_vec(), None).expect("mat"),
        created_at_unix: 1,
    };
    assert!(store.import_identity(reserved_req).is_err());

    // Traversal metadata rejected on registration.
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

    // Symlink inside certs_dir rejected on read and import.
    #[cfg(unix)]
    {
        let outside = _dir.path().join("outside.pem");
        fs::write(&outside, b"outside-secret").expect("write outside");
        let symlink_id = IdentityId::parse("sym-id").expect("sym id");
        let symlink_path = paths.certs_dir.join("sym-id.pem");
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

    // Bind bookmark to imported identity.
    let mut updated_bm1 = store.bookmark(&id1).expect("bm1").clone();
    updated_bm1.identity_id = Some(id_pem.clone());
    store.update_bookmark(updated_bm1).expect("update bm1");

    // F15: Audio settings + NaN/range rejection.
    let mut audio = AudioSettings {
        input_device_id: Some("mic-1".to_owned()),
        output_device_id: Some("out-1".to_owned()),
        transmission_mode: TransmissionMode::Continuous,
        ptt_shortcut: Some("Mouse4".to_owned()),
        ptt_release_delay_ms: 200,
        vad_threshold_db: -35.5,
        vad_hold_ms: 300,
        aec_enabled: false,
        noise_suppression_enabled: true,
        agc_enabled: false,
        master_output_gain: 1.5,
        opus_bitrate_bps: 64_000,
        opus_frame_ms: 10,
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
        density: UiDensity::Compact,
        mute_shortcut: Some("Ctrl+M".to_owned()),
        deafen_shortcut: Some("Ctrl+D".to_owned()),
        minimize_to_tray_on_close: true,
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
    assert_eq!(
        reloaded.identity(&id_p12).expect("p12").label,
        "Renamed P12"
    );
    assert_eq!(
        reloaded.read_identity_bytes(&id_p12).expect("read p12"),
        p12_bytes
    );

    // Resetting an override and removing an identity persist cleanly across reload.
    reloaded.reset_user_override(&ov_cert).expect("reset ov");
    reloaded.save_user_overrides().expect("save ov");
    reloaded.remove_identity(&id_pem).expect("remove pem");
    assert!(!pem_path.exists());

    let final_store = ConfigStore::open(paths).expect("final reload");
    assert_eq!(final_store.effective_user_override(&ov_cert), (1.0, false));
    assert_eq!(final_store.effective_user_override(&ov_name), (1.8, false));
    assert!(final_store.identity(&id_pem).is_none());
    assert_eq!(final_store.identities().len(), 1);
    assert_eq!(final_store.bookmarks().len(), 2);
}
