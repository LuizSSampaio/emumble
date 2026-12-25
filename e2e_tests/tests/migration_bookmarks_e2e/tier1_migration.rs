use emumble_core::{CURRENT_SCHEMA_VERSION, ConfigStore};

use crate::support_core::{
    add_bookmark, audio_settings, get_bookmark, new_bookmark, read_schema_version, remove_doc_keys,
    remove_schema_version, save_all, save_config, set_audio_settings, set_schema_version_u64,
    temp_paths,
};

#[test]
fn e2e_t1_f11_01_current_schema_version_persisted() {
    assert_eq!(CURRENT_SCHEMA_VERSION, 1);

    let (_dir, paths) = temp_paths();
    let store = ConfigStore::open(paths.clone()).expect("open empty store");
    save_all(&store).expect("save_all");

    let cfg_ver = read_schema_version(&paths.config_file());
    assert_eq!(cfg_ver, u64::from(CURRENT_SCHEMA_VERSION));

    let bmk_ver = read_schema_version(&paths.bookmarks_file());
    assert_eq!(bmk_ver, u64::from(CURRENT_SCHEMA_VERSION));
}

#[test]
fn e2e_t1_f11_02_reopen_v1_store_round_trip() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open store");

    let mut audio = audio_settings(&store).clone();
    audio.master_output_gain = 1.45;
    audio.ptt_release_delay_ms = 275;
    set_audio_settings(&mut store, audio).expect("set audio");

    let bmk = new_bookmark("Guild Server", "guild.example.org", "alice").expect("new bookmark");
    let bmk_id = add_bookmark(&mut store, bmk).expect("add bookmark");
    save_all(&store).expect("save_all");
    drop(store);

    let reopened = ConfigStore::open(paths).expect("reopen v1 store");
    assert!(
        (audio_settings(&reopened).master_output_gain - 1.45).abs() < 1e-6,
        "master_output_gain must persist"
    );
    assert_eq!(audio_settings(&reopened).ptt_release_delay_ms, 275);
    let loaded_bmk = get_bookmark(&reopened, &bmk_id).expect("bookmark present");
    assert_eq!(loaded_bmk.label, "Guild Server");
    assert_eq!(loaded_bmk.host, "guild.example.org");
    assert_eq!(loaded_bmk.username, "alice");
}

#[test]
fn e2e_t1_f11_03_migrate_v0_to_v1_preserves_data() {
    // Subcase A: explicit schema_version = 0 on config_file()
    let (_dir1, paths1) = temp_paths();
    {
        let mut store = ConfigStore::open(paths1.clone()).expect("open store");
        let mut audio = audio_settings(&store).clone();
        audio.master_output_gain = 1.6;
        audio.ptt_shortcut = Some("F13".to_owned());
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save config");
    }
    set_schema_version_u64(&paths1.config_file(), 0);

    let migrated1 = ConfigStore::open(paths1).expect("v0 with schema_version=0 must migrate");
    assert!((audio_settings(&migrated1).master_output_gain - 1.6).abs() < 1e-6);
    assert_eq!(
        audio_settings(&migrated1).ptt_shortcut.as_deref(),
        Some("F13")
    );

    // Subcase B: omitted schema_version header (legacy v0)
    let (_dir2, paths2) = temp_paths();
    {
        let mut store = ConfigStore::open(paths2.clone()).expect("open store");
        let mut audio = audio_settings(&store).clone();
        audio.vad_hold_ms = 420;
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save config");
    }
    remove_schema_version(&paths2.config_file());

    let migrated2 = ConfigStore::open(paths2).expect("v0 omitting schema_version must migrate");
    assert_eq!(audio_settings(&migrated2).vad_hold_ms, 420);
}

#[test]
fn e2e_t1_f11_04_serde_default_missing_optional_fields() {
    let (_dir, paths) = temp_paths();
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open store");
        let mut audio = audio_settings(&store).clone();
        audio.ptt_release_delay_ms = 310;
        audio.ptt_shortcut = Some("F13".to_owned());
        audio.input_device_id = Some("mic-0".to_owned());
        audio.output_device_id = Some("out-0".to_owned());
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save config");
    }

    remove_doc_keys(
        &paths.config_file(),
        &["ptt_shortcut", "input_device_id", "output_device_id"],
    );

    let reopened = ConfigStore::open(paths).expect("missing optional fields must default cleanly");
    assert_eq!(audio_settings(&reopened).ptt_release_delay_ms, 310);
    assert_eq!(audio_settings(&reopened).ptt_shortcut, None);
    assert_eq!(audio_settings(&reopened).input_device_id, None);
    assert_eq!(audio_settings(&reopened).output_device_id, None);
}

#[test]
fn e2e_t1_f11_05_resave_after_v0_migration_writes_v1() {
    let (_dir, paths) = temp_paths();
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open store");
        let mut audio = audio_settings(&store).clone();
        audio.master_output_gain = 0.85;
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save config");
    }
    set_schema_version_u64(&paths.config_file(), 0);

    let migrated = ConfigStore::open(paths.clone()).expect("migrate v0 -> v1");
    save_config(&migrated).expect("re-save after migration");

    assert_eq!(
        read_schema_version(&paths.config_file()),
        u64::from(CURRENT_SCHEMA_VERSION)
    );

    let reopened = ConfigStore::open(paths).expect("reopen persisted v1");
    assert!((audio_settings(&reopened).master_output_gain - 0.85).abs() < 1e-6);
}
