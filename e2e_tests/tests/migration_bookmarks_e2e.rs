mod support_core;

use emumble_core::{CURRENT_SCHEMA_VERSION, ConfigStore, EmumbleError, ServerId};
use support_core::{
    add_bookmark, assert_unix_mode, audio_settings, bookmark_with_fields, get_bookmark,
    list_bookmarks, new_bookmark, parse_identity_id, read_schema_version, remove_bookmark,
    remove_doc_keys, remove_schema_version, reorder_bookmarks, replace_doc_int_field,
    replace_doc_str_field, save_all, save_bookmarks, save_config, set_audio_settings,
    set_schema_version_str, set_schema_version_u32_max, set_schema_version_u64, temp_paths,
    update_bookmark, vdo_settings, write_corrupt_polyglot,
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

#[test]
fn e2e_t1_f12_01_default_bookmark_fields() {
    let bmk = new_bookmark("Community Mumble", "voice.example.org", "guest")
        .expect("minimal valid bookmark");
    assert_eq!(bmk.port, 64738);
    assert!(!bmk.auto_connect);
    assert_eq!(bmk.password, None);
    assert!(bmk.access_tokens.is_empty());
    assert_eq!(bmk.identity_id, None);
    assert_eq!(bmk.last_channel, None);
}

#[test]
fn e2e_t1_f12_02_add_bookmarks_preserves_order() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open store");

    let id_z = add_bookmark(
        &mut store,
        new_bookmark("Zulu", "zulu.example.org", "u1").expect("bmk"),
    )
    .expect("add Zulu");
    let id_a = add_bookmark(
        &mut store,
        new_bookmark("Alpha", "alpha.example.org", "u2").expect("bmk"),
    )
    .expect("add Alpha");
    let id_m = add_bookmark(
        &mut store,
        new_bookmark("Mike", "mike.example.org", "u3").expect("bmk"),
    )
    .expect("add Mike");

    save_bookmarks(&store).expect("save bookmarks");
    drop(store);

    let reopened = ConfigStore::open(paths).expect("reopen store");
    let ids: Vec<ServerId> = list_bookmarks(&reopened)
        .iter()
        .map(|b| b.id.clone())
        .collect();
    assert_eq!(ids, vec![id_z, id_a, id_m]);
}

#[test]
fn e2e_t1_f12_03_update_bookmark_preserves_server_id() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open store");

    let initial = new_bookmark("Initial", "old.example.org", "old_user").expect("initial");
    let stable_id = add_bookmark(&mut store, initial).expect("add");
    let cert_id = parse_identity_id("guild-cert").expect("valid identity id");

    let mut updated = bookmark_with_fields(
        "Updated Guild",
        "new.example.org",
        64740,
        "new_user",
        Some("ServerPass#2026"),
        &["token-alpha", "token-beta"],
        Some(cert_id.clone()),
        true,
        Some(&["Lobby", "Raid"]),
    )
    .expect("updated bookmark");
    updated.id = stable_id.clone();

    update_bookmark(&mut store, updated).expect("update bookmark");
    save_bookmarks(&store).expect("save bookmarks");
    drop(store);

    let reopened = ConfigStore::open(paths).expect("reopen");
    let loaded = get_bookmark(&reopened, &stable_id).expect("bookmark with stable id");
    assert_eq!(loaded.id, stable_id);
    assert_eq!(loaded.label, "Updated Guild");
    assert_eq!(loaded.host, "new.example.org");
    assert_eq!(loaded.port, 64740);
    assert_eq!(loaded.username, "new_user");
    assert_eq!(loaded.password.as_deref(), Some("ServerPass#2026"));
    assert_eq!(loaded.access_tokens, vec!["token-alpha", "token-beta"]);
    assert_eq!(loaded.identity_id.as_ref(), Some(&cert_id));
    assert!(loaded.auto_connect);
    assert_eq!(
        loaded.last_channel.as_deref(),
        Some(&["Lobby".to_owned(), "Raid".to_owned()][..])
    );
}

#[test]
fn e2e_t1_f12_04_reorder_bookmarks_persists() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open store");

    let id_a = add_bookmark(&mut store, new_bookmark("A", "a.org", "u").expect("a")).expect("add");
    let id_b = add_bookmark(&mut store, new_bookmark("B", "b.org", "u").expect("b")).expect("add");
    let id_c = add_bookmark(&mut store, new_bookmark("C", "c.org", "u").expect("c")).expect("add");

    let target_order = vec![id_c.clone(), id_a.clone(), id_b.clone()];
    reorder_bookmarks(&mut store, &target_order).expect("reorder [C, A, B]");
    save_bookmarks(&store).expect("save");
    drop(store);

    let reopened = ConfigStore::open(paths).expect("reopen");
    let loaded_ids: Vec<ServerId> = list_bookmarks(&reopened)
        .iter()
        .map(|b| b.id.clone())
        .collect();
    assert_eq!(loaded_ids, target_order);
}

#[test]
fn e2e_t1_f12_05_delete_bookmark_and_debug_redacts() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open store");

    let secret_pw = "UltraSecretServerPassword!99";
    let secret_tok = "SecretChannelAccessToken!77";
    let bmk_a = new_bookmark("Alpha", "a.example.org", "alice").expect("a");
    let bmk_b = bookmark_with_fields(
        "Beta",
        "b.example.org",
        64738,
        "bob",
        Some(secret_pw),
        &[secret_tok],
        None,
        false,
        None,
    )
    .expect("b");
    let bmk_c = new_bookmark("Gamma", "c.example.org", "carol").expect("c");

    let dbg = format!("{bmk_b:?}");
    assert!(
        !dbg.contains(secret_pw),
        "ServerBookmark Debug must redact password"
    );
    assert!(
        !dbg.contains(secret_tok),
        "ServerBookmark Debug must redact access_tokens"
    );
    assert!(
        dbg.contains("Beta"),
        "non-secret label should remain visible"
    );

    let id_a = add_bookmark(&mut store, bmk_a).expect("add a");
    let id_b = add_bookmark(&mut store, bmk_b).expect("add b");
    let id_c = add_bookmark(&mut store, bmk_c).expect("add c");

    remove_bookmark(&mut store, &id_b).expect("delete b");
    save_bookmarks(&store).expect("save");
    drop(store);

    let reopened = ConfigStore::open(paths).expect("reopen");
    assert!(get_bookmark(&reopened, &id_b).is_none());
    let remaining: Vec<ServerId> = list_bookmarks(&reopened)
        .iter()
        .map(|b| b.id.clone())
        .collect();
    assert_eq!(remaining, vec![id_a, id_c]);
}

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

#[test]
fn e2e_t2_f12_01_invalid_bookmark_host_or_port_rejected() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open");
    let valid = new_bookmark("Valid", "valid.example.org", "alice").expect("valid");
    let valid_id = add_bookmark(&mut store, valid).expect("add valid");
    save_bookmarks(&store).expect("save valid");
    let disk_before = std::fs::read(paths.bookmarks_file()).expect("read disk");

    for bad_host in ["", "   "] {
        let res = new_bookmark("BadHost", bad_host, "alice");
        assert!(
            matches!(res, Err(EmumbleError::Validation(_))),
            "empty/whitespace host {bad_host:?} must fail validation, got {res:?}"
        );
    }

    let bad_port = bookmark_with_fields(
        "BadPort",
        "valid.example.org",
        0,
        "alice",
        None,
        &[],
        None,
        false,
        None,
    );
    assert!(
        matches!(bad_port, Err(EmumbleError::Validation(_))),
        "port = 0 must fail validation, got {bad_port:?}"
    );

    // Also attempt updating an existing bookmark to invalid port/host directly if fields are public
    let mut mutated = get_bookmark(&store, &valid_id).expect("exists").clone();
    mutated.port = 0;
    let upd_res = update_bookmark(&mut store, mutated);
    assert!(matches!(upd_res, Err(EmumbleError::Validation(_))));

    let disk_after = std::fs::read(paths.bookmarks_file()).expect("read disk after");
    assert_eq!(
        disk_before, disk_after,
        "failed validation must not mutate persisted bookmarks on disk"
    );
}

#[test]
fn e2e_t2_f12_02_duplicate_and_unknown_bookmark_id_errors() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open");

    let b1 = new_bookmark("First", "one.example.org", "u1").expect("b1");
    let id1 = add_bookmark(&mut store, b1.clone()).expect("add b1");

    let dup_res = add_bookmark(&mut store, b1);
    assert!(
        matches!(dup_res, Err(EmumbleError::Validation(_))),
        "duplicate ServerId on add_bookmark must fail cleanly, got {dup_res:?}"
    );

    let mut ghost = new_bookmark("Ghost", "ghost.example.org", "u2").expect("ghost");
    let unknown_id = ServerId::new_v4();
    assert_ne!(unknown_id, id1);
    ghost.id = unknown_id.clone();

    let upd_unknown = update_bookmark(&mut store, ghost);
    assert!(
        matches!(upd_unknown, Err(EmumbleError::NotFound(_))),
        "updating unknown bookmark ID must return Err(NotFound), got {upd_unknown:?}"
    );

    let del_unknown = remove_bookmark(&mut store, &unknown_id);
    assert!(
        matches!(del_unknown, Err(EmumbleError::NotFound(_))),
        "deleting unknown bookmark ID must return Err(NotFound), got {del_unknown:?}"
    );
}

#[test]
fn e2e_t2_f12_03_invalid_reorder_preserves_prior_order() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open");

    let id_a = add_bookmark(&mut store, new_bookmark("A", "a.org", "u").expect("a")).expect("add");
    let id_b = add_bookmark(&mut store, new_bookmark("B", "b.org", "u").expect("b")).expect("add");
    let expected = vec![id_a.clone(), id_b.clone()];

    // Missing ID
    assert!(matches!(
        reorder_bookmarks(&mut store, std::slice::from_ref(&id_a)),
        Err(EmumbleError::Validation(_) | EmumbleError::NotFound(_))
    ));
    // Duplicate ID
    assert!(matches!(
        reorder_bookmarks(&mut store, &[id_a.clone(), id_a.clone()]),
        Err(EmumbleError::Validation(_))
    ));
    // Unknown ID
    let ghost = ServerId::new_v4();
    assert!(matches!(
        reorder_bookmarks(&mut store, &[id_a.clone(), ghost]),
        Err(EmumbleError::Validation(_) | EmumbleError::NotFound(_))
    ));

    let current: Vec<ServerId> = list_bookmarks(&store)
        .iter()
        .map(|b| b.id.clone())
        .collect();
    assert_eq!(
        current, expected,
        "invalid reorder attempts must preserve original order untouched"
    );
}

#[test]
fn e2e_t2_f12_04_unicode_and_boundary_ports_round_trip() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open");

    let b_min = bookmark_with_fields(
        "Café 🎙️ Server",
        "xn--caf-dma.example.org",
        1,
        "Usuário_Ü",
        None,
        &[],
        None,
        true,
        Some(&["Geral", "Áudio 🔊"]),
    )
    .expect("port 1 unicode bookmark");

    let b_max = bookmark_with_fields(
        "日本語サーバー",
        "tokyo.example.org",
        65535,
        "ユーザー",
        None,
        &[],
        None,
        false,
        None,
    )
    .expect("port 65535 unicode bookmark");

    let id_min = add_bookmark(&mut store, b_min).expect("add min");
    let id_max = add_bookmark(&mut store, b_max).expect("add max");
    save_bookmarks(&store).expect("save");
    drop(store);

    let reopened = ConfigStore::open(paths).expect("reopen");
    let r_min = get_bookmark(&reopened, &id_min).expect("min");
    assert_eq!(r_min.label, "Café 🎙️ Server");
    assert_eq!(r_min.port, 1);
    assert_eq!(r_min.username, "Usuário_Ü");
    assert_eq!(
        r_min.last_channel.as_deref(),
        Some(&["Geral".to_owned(), "Áudio 🔊".to_owned()][..])
    );

    let r_max = get_bookmark(&reopened, &id_max).expect("max");
    assert_eq!(r_max.label, "日本語サーバー");
    assert_eq!(r_max.port, 65535);
    assert_eq!(r_max.username, "ユーザー");
}

#[test]
fn e2e_t2_f12_05_bookmark_secrets_0600_perms_and_redacted() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open");

    let secret_pw = "TopSecretBookmarkPw_42";
    let secret_tok = "TopSecretAccessTok_84";
    let bmk = bookmark_with_fields(
        "Secret Guild",
        "secret.example.org",
        64738,
        "agent",
        Some(secret_pw),
        &[secret_tok],
        None,
        false,
        None,
    )
    .expect("bookmark with secrets");

    let dbg = format!("{bmk:?}");
    assert!(!dbg.contains(secret_pw));
    assert!(!dbg.contains(secret_tok));

    add_bookmark(&mut store, bmk).expect("add");
    save_bookmarks(&store).expect("save bookmarks");

    assert_unix_mode(&paths.bookmarks_file(), 0o600);
}
