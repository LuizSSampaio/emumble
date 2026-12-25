use emumble_core::ConfigStore;

use crate::support_core::{
    AudioTxMode, add_bookmark, audio_settings, audio_tx_mode, bookmark_with_fields, get_bookmark,
    remove_doc_keys, save_bookmarks, save_config, set_audio_settings, set_audio_tx_mode,
    set_schema_version_u64, temp_paths, vdo_settings,
};

#[test]
fn e2e_t3_14_migration_and_bookmarks_v0_to_v1_defaults() {
    let (_dir, paths) = temp_paths();
    let id;
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let bmk = bookmark_with_fields(
            "Legacy Bookmark",
            "legacy.mumble.org",
            64738,
            "veteran",
            None,
            &[],
            None,
            true,
            Some(&["Root", "Lounge"]),
        )
        .expect("bmk");
        id = add_bookmark(&mut store, bmk).expect("add");
        save_bookmarks(&store).expect("save");
    }

    set_schema_version_u64(&paths.bookmarks_file(), 0);
    remove_doc_keys(&paths.bookmarks_file(), &["auto_connect", "last_channel"]);

    let migrated = ConfigStore::open(paths.clone()).expect("migrate v0 bookmarks");
    let loaded = get_bookmark(&migrated, &id).expect("bookmark preserved");
    assert_eq!(loaded.id, id);
    assert_eq!(loaded.host, "legacy.mumble.org");
    assert_eq!(loaded.port, 64738);
    assert!(!loaded.auto_connect);
    assert_eq!(loaded.last_channel, None);
}

#[test]
fn e2e_t3_15_migration_and_audio_missing_opus_dsp_defaults() {
    let (_dir, paths) = temp_paths();
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        set_audio_tx_mode(&mut audio, AudioTxMode::PushToTalk);
        audio.ptt_shortcut = Some("ScrollLock".to_owned());
        audio.vad_threshold_db = -42.0;
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save");
    }

    set_schema_version_u64(&paths.config_file(), 0);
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

    let migrated = ConfigStore::open(paths).expect("migrate v0 partial audio");
    let loaded = audio_settings(&migrated);
    assert_eq!(audio_tx_mode(loaded), AudioTxMode::PushToTalk);
    assert_eq!(loaded.ptt_shortcut.as_deref(), Some("ScrollLock"));
    assert!((loaded.vad_threshold_db - (-42.0)).abs() < 1e-5);
    assert!(loaded.opus_frame_ms == 10 || loaded.opus_frame_ms == 20);
    assert!(loaded.opus_bitrate_bps > 0);
}

#[test]
fn e2e_t3_16_migration_and_vdo_ui_missing_sections_default() {
    let (_dir, paths) = temp_paths();
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.master_output_gain = 1.33;
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save");
    }

    set_schema_version_u64(&paths.config_file(), 0);
    remove_doc_keys(&paths.config_file(), &["vdo", "ui"]);

    let migrated = ConfigStore::open(paths).expect("migrate v0 missing vdo/ui");
    assert_eq!(vdo_settings(&migrated).signaling_url, "wss://wss.vdo.ninja");
    assert!((audio_settings(&migrated).master_output_gain - 1.33).abs() < 1e-6);
}
