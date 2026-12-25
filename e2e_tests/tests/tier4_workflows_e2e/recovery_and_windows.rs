use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;

use emumble_core::error::EmumbleError;
use emumble_core::storage::FileSensitivity;
use tempfile::TempDir;

use crate::support_app;

#[test]
fn e2e_t4_07_legacy_v0_upgrade_and_corrupt_config_recovery() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open fresh store");

    let mut audio = support_app::store_audio_settings(&store);
    support_app::configure_vad_audio(&mut audio, 420, 1.4);
    support_app::store_save_audio_settings(&mut store, audio).expect("save audio settings");

    let bookmark = support_app::new_bookmark(
        "Legacy Server",
        "legacy.example.org",
        64738,
        "legacy_user",
        None,
        vec![],
        None,
    );
    support_app::store_add_bookmark(&mut store, bookmark).expect("save bookmark");
    drop(store);

    support_app::downgrade_config_file_to_v0_missing_new_sections(&paths.config_file());

    let mut migrated = support_app::open_store(paths.clone()).expect("migrate v0 config to v1");
    let migrated_audio = support_app::store_audio_settings(&migrated);
    support_app::assert_vad_audio_matches(&migrated_audio, 420, 1.4);
    assert_eq!(
        support_app::vdo_signaling_url(&support_app::store_vdo_settings(&migrated)),
        "wss://wss.vdo.ninja"
    );
    assert_eq!(support_app::store_bookmarks(&migrated).len(), 1);
    assert_eq!(support_app::schema_version_const(), 1);

    // Re-save to confirm v1 persistence after migration.
    support_app::store_save_audio_settings(&mut migrated, migrated_audio)
        .expect("re-save post-migration audio settings");
    drop(migrated);

    // Corrupt config file with syntax invalid in both TOML and JSON.
    let corrupt_payload = b"<<<INVALID_SYNTAX>>> {{{";
    support_app::write_raw_atomic(
        &paths.config_file(),
        corrupt_payload,
        FileSensitivity::Standard,
    )
    .expect("seed corrupt config file");

    let corrupt_res = support_app::open_store(paths.clone());
    let preserved_in_place = fs::read(paths.config_file()).ok().as_deref() == Some(corrupt_payload);
    let preserved_in_backup = fs::read_dir(&paths.config_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .any(|entry| fs::read(entry.path()).ok().as_deref() == Some(corrupt_payload));

    assert!(
        matches!(corrupt_res, Err(EmumbleError::ConfigParse { .. })) || preserved_in_backup,
        "corrupt config must return ConfigParse or quarantine corrupt payload: {corrupt_res:?}"
    );
    assert!(
        preserved_in_place || preserved_in_backup,
        "corrupt config bytes must be preserved on disk rather than silently destroyed"
    );
}

#[test]
fn e2e_t4_09_windows_path_mapping_and_secret_atomic_durability() {
    let mut win_env: BTreeMap<&str, OsString> = BTreeMap::new();
    win_env.insert("APPDATA", OsString::from("C:/Users/Alice/AppData/Roaming"));
    win_env.insert(
        "LOCALAPPDATA",
        OsString::from("C:/Users/Alice/AppData/Local"),
    );
    let win_paths = support_app::windows_paths_from_map(&win_env).expect("resolve Windows paths");
    let cfg_norm = support_app::normalize_separators(&win_paths.config_dir);
    let data_norm = support_app::normalize_separators(&win_paths.data_dir);
    let certs_norm = support_app::normalize_separators(&win_paths.certs_dir);
    let logs_norm = support_app::normalize_separators(&win_paths.logs_dir);

    assert!(cfg_norm.contains("AppData/Roaming") && cfg_norm.ends_with("/emumble"));
    assert!(data_norm.contains("AppData/Local") && data_norm.ends_with("/emumble"));
    assert!(certs_norm.starts_with(&data_norm) && certs_norm.ends_with("/certs"));
    assert!(logs_norm.starts_with(&data_norm) && logs_norm.ends_with("/logs"));

    let mut fallback_env: BTreeMap<&str, OsString> = BTreeMap::new();
    fallback_env.insert("USERPROFILE", OsString::from("C:/Users/Bob"));
    let fallback_paths =
        support_app::windows_paths_from_map(&fallback_env).expect("resolve USERPROFILE fallback");
    assert!(
        support_app::normalize_separators(&fallback_paths.config_dir)
            .ends_with("AppData/Roaming/emumble")
    );
    assert!(
        support_app::normalize_separators(&fallback_paths.data_dir)
            .ends_with("AppData/Local/emumble")
    );

    // Exercise atomic secret overwrite & concurrent saves in isolated temp dir.
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    fs::create_dir_all(&paths.config_dir).expect("create config dir");
    let secret_file = paths.config_dir.join("secret_probe.bin");
    fs::write(&secret_file, b"permissive_initial_contents").expect("seed 0644 file");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&secret_file, fs::Permissions::from_mode(0o644))
            .expect("set initial 0644 perms");
    }

    support_app::write_raw_atomic(
        &secret_file,
        b"rotated_secret_bytes",
        FileSensitivity::Secret,
    )
    .expect("atomic secret overwrite");
    assert_eq!(
        support_app::read_raw_bytes(&secret_file)
            .expect("read secret file")
            .as_deref(),
        Some(b"rotated_secret_bytes".as_slice())
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&secret_file)
            .expect("stat secret file")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            mode, 0o600,
            "atomic secret overwrite must enforce 0600 rather than inheriting 0644"
        );
    }

    let concurrent_target = paths.data_dir.join("concurrent_atomic.dat");
    let payloads: Vec<Vec<u8>> = (0..8)
        .map(|i| format!("payload-writer-{i:02}-{}", "X".repeat(256)).into_bytes())
        .collect();
    std::thread::scope(|scope| {
        for payload in &payloads {
            let target = concurrent_target.clone();
            scope.spawn(move || {
                support_app::write_raw_atomic(&target, payload, FileSensitivity::Secret)
                    .expect("concurrent atomic write succeeds");
            });
        }
    });

    let final_bytes = support_app::read_raw_bytes(&concurrent_target)
        .expect("read final concurrent payload")
        .expect("concurrent file must exist");
    assert!(
        payloads.contains(&final_bytes),
        "concurrent atomic writes must yield one complete payload without tearing"
    );
    assert_eq!(
        support_app::count_stray_temp_files(&paths.config_dir),
        0,
        "config_dir must have zero stray temp files"
    );
    assert_eq!(
        support_app::count_stray_temp_files(&paths.data_dir),
        0,
        "data_dir must have zero stray temp files"
    );
}
