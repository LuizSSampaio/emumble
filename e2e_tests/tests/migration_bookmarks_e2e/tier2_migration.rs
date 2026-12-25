use emumble_core::{ConfigStore, EmumbleError};

use crate::support_core::{
    add_bookmark, audio_settings, new_bookmark, remove_doc_keys, remove_schema_version,
    replace_doc_int_field, replace_doc_str_field, save_bookmarks, save_config,
    set_schema_version_str, set_schema_version_u32_max, set_schema_version_u64, temp_paths,
    vdo_settings, write_corrupt_polyglot,
};

#[test]
fn e2e_t2_f11_01_future_schema_version_2_rejected() {
    let (_dir, paths) = temp_paths();
    {
        let store = ConfigStore::open(paths.clone()).expect("open");
        save_config(&store).expect("save config");
    }
    set_schema_version_u64(&paths.config_file(), 2);

    let err = ConfigStore::open(paths);
    assert!(
        matches!(
            err,
            Err(EmumbleError::UnsupportedSchemaVersion {
                found: 2,
                max_supported: 1
            })
        ),
        "expected UnsupportedSchemaVersion(2, 1), got {err:?}"
    );
}

#[test]
fn e2e_t2_f11_02_future_schema_version_u32_max_rejected() {
    let (_dir, paths) = temp_paths();
    {
        let store = ConfigStore::open(paths.clone()).expect("open");
        save_config(&store).expect("save config");
    }
    set_schema_version_u32_max(&paths.config_file());

    let err = ConfigStore::open(paths);
    assert!(
        matches!(
            err,
            Err(EmumbleError::UnsupportedSchemaVersion {
                found,
                max_supported: 1
            }) if found == u32::MAX
        ),
        "expected UnsupportedSchemaVersion(u32::MAX, 1), got {err:?}"
    );
}

#[test]
fn e2e_t2_f11_03_malformed_syntax_config_parse_error() {
    let (_dir1, paths1) = temp_paths();
    let cfg_path1 = paths1.config_file();
    write_corrupt_polyglot(&cfg_path1);
    let err1 = ConfigStore::open(paths1);
    assert!(
        matches!(err1, Err(EmumbleError::ConfigParse { ref path, .. }) if path == &cfg_path1),
        "malformed syntax must return Err(ConfigParse) naming {}, got {err1:?}",
        cfg_path1.display()
    );

    let (_dir2, paths2) = temp_paths();
    {
        let store = ConfigStore::open(paths2.clone()).expect("open");
        save_config(&store).expect("save config");
    }
    let cfg_path2 = paths2.config_file();
    set_schema_version_str(&cfg_path2, "not_a_num");
    let err2 = ConfigStore::open(paths2);
    assert!(
        matches!(err2, Err(EmumbleError::ConfigParse { ref path, .. }) if path == &cfg_path2),
        "wrong schema_version type must return Err(ConfigParse) naming {}, got {err2:?}",
        cfg_path2.display()
    );
}

#[test]
fn e2e_t2_f11_04_minimal_v1_missing_subtables_defaults() {
    let (_dir, paths) = temp_paths();
    {
        let store = ConfigStore::open(paths.clone()).expect("open");
        save_config(&store).expect("save config");
    }
    remove_doc_keys(&paths.config_file(), &["vdo", "ui"]);

    let reopened = ConfigStore::open(paths).expect("minimal v1 missing subtables must succeed");
    assert_eq!(vdo_settings(&reopened).signaling_url, "wss://wss.vdo.ninja");
    assert!((audio_settings(&reopened).master_output_gain - 1.0).abs() < 1e-6);
}

#[test]
fn e2e_t2_f11_05_v0_invalid_field_values_rejected() {
    // Subcase A: v0 bookmarks file with port = 0
    let (_dir1, paths1) = temp_paths();
    {
        let mut store = ConfigStore::open(paths1.clone()).expect("open");
        add_bookmark(
            &mut store,
            new_bookmark("Legacy", "legacy.example.org", "user").expect("bmk"),
        )
        .expect("add");
        save_bookmarks(&store).expect("save");
    }
    set_schema_version_u64(&paths1.bookmarks_file(), 0);
    replace_doc_int_field(&paths1.bookmarks_file(), &["port"], 0);

    let res1 = ConfigStore::open(paths1);
    assert!(
        matches!(
            res1,
            Err(EmumbleError::Validation(_) | EmumbleError::ConfigParse { .. })
        ),
        "v0 bookmark with port = 0 must fail validation on load, got {res1:?}"
    );

    // Subcase B: v0 bookmarks file with empty host
    let (_dir2, paths2) = temp_paths();
    {
        let mut store = ConfigStore::open(paths2.clone()).expect("open");
        add_bookmark(
            &mut store,
            new_bookmark("Legacy2", "legacy2.example.org", "user").expect("bmk"),
        )
        .expect("add");
        save_bookmarks(&store).expect("save");
    }
    remove_schema_version(&paths2.bookmarks_file());
    replace_doc_str_field(&paths2.bookmarks_file(), &["host"], "");

    let res2 = ConfigStore::open(paths2);
    assert!(
        matches!(
            res2,
            Err(EmumbleError::Validation(_) | EmumbleError::ConfigParse { .. })
        ),
        "v0 bookmark with empty host must fail validation on load, got {res2:?}"
    );
}
