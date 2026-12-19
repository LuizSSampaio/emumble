mod support_core;

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

use emumble_core::{
    AppPaths, CURRENT_SCHEMA_VERSION, ConfigStore, EmumbleError, FileSensitivity,
    ServerEndpointKey, TargetPlatform, write_atomic,
};
use support_core::{
    AudioTxMode, IdentityKind, TofuCertInput, TofuOutcome, add_bookmark, assert_unix_mode,
    audio_settings, audio_tx_mode, bookmark_with_fields, delete_identity, get_bookmark,
    get_identity, get_user_override, list_bookmarks, list_dir_names, managed_identity_path,
    new_bookmark, parse_identity_id, read_identity_bytes, read_schema_version, remove_bookmark,
    remove_doc_keys, reorder_bookmarks, save_all, save_bookmarks, save_config, save_trusted_certs,
    save_user_overrides, set_audio_settings, set_audio_tx_mode, set_schema_version_u64,
    set_user_override, store_managed_identity, temp_paths, tofu_get, tofu_trust_first, tofu_verify,
    update_bookmark, user_key_cert_hash, user_key_name, user_override_key, vdo_settings,
    write_corrupt_polyglot,
};
use tempfile::TempDir;

const SHA256_1: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const SHA256_2: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const SHA1_1: &str = "1111111111111111111111111111111111111111";

#[test]
fn e2e_t3_11_paths_and_atomic_storage_routing_perms() {
    let dir = TempDir::new().expect("temp dir");
    let cfg_home = dir.path().join("cfg_home");
    let data_home = dir.path().join("data_home");
    let state_home = dir.path().join("state_home");

    let paths = AppPaths::resolve_for(TargetPlatform::Linux, |k| match k {
        "XDG_CONFIG_HOME" => Some(OsString::from(&cfg_home)),
        "XDG_DATA_HOME" => Some(OsString::from(&data_home)),
        "XDG_STATE_HOME" => Some(OsString::from(&state_home)),
        _ => None,
    })
    .expect("resolve_for");

    assert_eq!(
        paths.config_file().parent(),
        Some(paths.config_dir.as_path())
    );
    assert_eq!(
        paths.bookmarks_file().parent(),
        Some(paths.config_dir.as_path())
    );
    assert_eq!(
        paths.trusted_certs_file().parent(),
        Some(paths.data_dir.as_path())
    );
    assert_eq!(
        paths.identities_file().parent(),
        Some(paths.data_dir.as_path())
    );
    assert_eq!(
        paths.user_overrides_file().parent(),
        Some(paths.data_dir.as_path())
    );

    let mut store = ConfigStore::open(paths.clone()).expect("open");
    let bmk = bookmark_with_fields(
        "Secret Guild",
        "guild.example.org",
        64738,
        "alice",
        Some("GuildSecretPassword!"),
        &["TokA"],
        None,
        false,
        None,
    )
    .expect("bmk");
    add_bookmark(&mut store, bmk).expect("add");
    store_managed_identity(
        &mut store,
        parse_identity_id("key-1").expect("id"),
        "Key 1",
        IdentityKind::Pem,
        b"PRIVATE-KEY-DATA",
        None,
    )
    .expect("add ident");
    save_all(&store).expect("save all");

    assert_unix_mode(&paths.bookmarks_file(), 0o600);
    assert_unix_mode(&paths.identities_file(), 0o600);
    assert_unix_mode(&paths.certs_dir, 0o700);
    assert_unix_mode(
        &managed_identity_path(&paths, &parse_identity_id("key-1").expect("id"), "pem")
            .expect("path"),
        0o600,
    );

    // Ensure no stray .tmp files exist in either config_dir or data_dir
    for d in [&paths.config_dir, &paths.data_dir, &paths.certs_dir] {
        for name in list_dir_names(d) {
            assert!(
                !name.contains(".tmp"),
                "unexpected temp file {name} in {}",
                d.display()
            );
        }
    }
}

#[test]
fn e2e_t3_12_paths_and_managed_identity_certs_dir_0600() {
    let (_dir, paths) = temp_paths();
    let id = parse_identity_id("managed_client-01").expect("id");
    let pem_payload = b"-----BEGIN CERTIFICATE-----\nCERT\n-----END CERTIFICATE-----\n";

    let mut store = ConfigStore::open(paths.clone()).expect("open");
    store_managed_identity(
        &mut store,
        id.clone(),
        "Managed 01",
        IdentityKind::Pem,
        pem_payload,
        None,
    )
    .expect("store managed identity");
    save_all(&store).expect("save");

    let resolved_path: PathBuf = managed_identity_path(&paths, &id, ".pem").expect("managed path");
    assert_eq!(resolved_path.parent(), Some(paths.certs_dir.as_path()));
    assert_eq!(
        resolved_path.file_name().and_then(|s| s.to_str()),
        Some("managed_client-01.pem")
    );
    assert_eq!(fs::read(&resolved_path).expect("read cert"), pem_payload);
    assert_unix_mode(&paths.certs_dir, 0o700);
    assert_unix_mode(&resolved_path, 0o600);
}

#[test]
fn e2e_t3_13_atomic_storage_and_migration_corrupt_durability() {
    let (_dir, paths) = temp_paths();
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.master_output_gain = 1.7;
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save");
    }

    // Write v0 payload atomically via write_atomic, then migrate via ConfigStore::open
    set_schema_version_u64(&paths.config_file(), 0);
    let v0_bytes = fs::read(paths.config_file()).expect("read v0");
    write_atomic(&paths.config_file(), &v0_bytes, FileSensitivity::Standard)
        .expect("atomic v0 write");

    let migrated = ConfigStore::open(paths.clone()).expect("migrate v0");
    assert!((audio_settings(&migrated).master_output_gain - 1.7).abs() < 1e-6);
    save_config(&migrated).expect("persist v1");
    assert_eq!(
        read_schema_version(&paths.config_file()),
        u64::from(CURRENT_SCHEMA_VERSION)
    );

    // Now overwrite atomically with corrupt polyglot bytes and verify non-panic + preservation/error
    write_corrupt_polyglot(&paths.config_file());
    let corrupt_bytes = fs::read(paths.config_file()).expect("read corrupt");
    match ConfigStore::open(paths.clone()) {
        Err(EmumbleError::ConfigParse { .. }) => {
            assert_eq!(
                fs::read(paths.config_file()).expect("intact"),
                corrupt_bytes
            );
        }
        Ok(_) => {
            let cfg_dir = paths.config_file().parent().unwrap().to_path_buf();
            let preserved = list_dir_names(&cfg_dir).into_iter().any(|n| {
                let p = cfg_dir.join(n);
                p.is_file() && fs::read(&p).ok().as_deref() == Some(corrupt_bytes.as_slice())
            });
            assert!(preserved, "corrupt payload must be preserved if recovered");
        }
        Err(other) => panic!("unexpected error on corrupt payload: {other:?}"),
    }
}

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

#[test]
fn e2e_t3_17_bookmarks_and_identity_cross_reference_lifecycle() {
    let (_dir, paths) = temp_paths();
    let id1 = parse_identity_id("guild-cert-1").expect("id1");
    let id2 = parse_identity_id("guild-cert-2").expect("id2");

    let bmk_id1;
    let bmk_id2;
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        store_managed_identity(
            &mut store,
            id1.clone(),
            "Cert One",
            IdentityKind::Pem,
            b"PEM-CERT-ONE",
            None,
        )
        .expect("add id1");
        store_managed_identity(
            &mut store,
            id2.clone(),
            "Cert Two",
            IdentityKind::Pem,
            b"PEM-CERT-TWO",
            None,
        )
        .expect("add id2");

        let b1 = bookmark_with_fields(
            "Server One",
            "one.example.org",
            64738,
            "alice",
            None,
            &[],
            Some(id1.clone()),
            false,
            None,
        )
        .expect("b1");
        let b2 = bookmark_with_fields(
            "Server Two",
            "two.example.org",
            64738,
            "bob",
            None,
            &[],
            Some(id2.clone()),
            false,
            None,
        )
        .expect("b2");

        bmk_id1 = add_bookmark(&mut store, b1).expect("add b1");
        bmk_id2 = add_bookmark(&mut store, b2).expect("add b2");
        save_all(&store).expect("save all");
    }

    // Remove bookmark 1 -> identity 1 must stay intact; delete identity 2 -> bookmark 2 must still load cleanly
    {
        let mut reopened = ConfigStore::open(paths.clone()).expect("reopen 1");
        assert_eq!(
            get_bookmark(&reopened, &bmk_id1).and_then(|b| b.identity_id.as_ref()),
            Some(&id1)
        );
        remove_bookmark(&mut reopened, &bmk_id1).expect("remove b1");
        delete_identity(&mut reopened, &id2).expect("delete id2");
        save_all(&reopened).expect("save updated");
    }

    let final_store = ConfigStore::open(paths).expect("reopen 2");
    assert!(get_identity(&final_store, &id1).is_some());
    assert_eq!(
        read_identity_bytes(&final_store, &id1).expect("read id1"),
        b"PEM-CERT-ONE"
    );
    assert!(get_identity(&final_store, &id2).is_none());
    assert!(get_bookmark(&final_store, &bmk_id2).is_some());
}

#[test]
fn e2e_t3_18_bookmarks_reorder_rename_preserves_user_overrides() {
    let (_dir, paths) = temp_paths();

    let id_a;
    let id_b;
    let id_c;
    let ovr_cert;
    let ovr_name;

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        id_a = add_bookmark(
            &mut store,
            new_bookmark("Alpha", "alpha.example.org", "u").expect("a"),
        )
        .expect("add a");
        id_b = add_bookmark(
            &mut store,
            new_bookmark("Beta", "beta.example.org", "u").expect("b"),
        )
        .expect("add b");
        id_c = add_bookmark(
            &mut store,
            new_bookmark("Gamma", "gamma.example.org", "u").expect("c"),
        )
        .expect("add c");

        ovr_cert = user_override_key(
            id_b.clone(),
            user_key_cert_hash("abcdef0123456789abcdef0123456789").expect("hash"),
        );
        ovr_name = user_override_key(id_b.clone(), user_key_name("guest_user").expect("name"));

        set_user_override(&mut store, ovr_cert.clone(), 0.35, true).expect("set cert ovr");
        set_user_override(&mut store, ovr_name.clone(), 1.85, false).expect("set name ovr");

        // Rename & re-host Beta keeping ServerId stable, reorder [C, B, A], then delete A
        let mut edited_b = get_bookmark(&store, &id_b).expect("beta").clone();
        edited_b.label = "Beta Renamed".to_owned();
        edited_b.host = "beta-v2.example.org".to_owned();
        update_bookmark(&mut store, edited_b).expect("update beta");
        reorder_bookmarks(&mut store, &[id_c.clone(), id_b.clone(), id_a.clone()])
            .expect("reorder");
        remove_bookmark(&mut store, &id_a).expect("remove alpha");
        save_all(&store).expect("save all");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    let order: Vec<_> = list_bookmarks(&reopened)
        .iter()
        .map(|b| b.id.clone())
        .collect();
    assert_eq!(order, vec![id_c, id_b.clone()]);

    let beta = get_bookmark(&reopened, &id_b).expect("beta present");
    assert_eq!(beta.label, "Beta Renamed");
    assert_eq!(beta.host, "beta-v2.example.org");

    let (v_cert, m_cert) = get_user_override(&reopened, &ovr_cert);
    assert!((v_cert - 0.35).abs() < 1e-6 && m_cert);

    let (v_name, m_name) = get_user_override(&reopened, &ovr_name);
    assert!((v_name - 1.85).abs() < 1e-6 && !m_name);
}

#[test]
fn e2e_t3_19_tofu_mismatch_preserves_atomic_cert_file() {
    let (_dir, paths) = temp_paths();
    let ep = ServerEndpointKey::new("atomic-tofu.example.org", 64738).expect("ep");

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        tofu_trust_first(
            &mut store,
            ep.clone(),
            TofuCertInput {
                sha256_hex: SHA256_1,
                sha1_hex: Some(SHA1_1),
                subject: Some("CN=original"),
                issuer: None,
                valid_from: None,
                valid_until: None,
            },
        )
        .expect("trust original");
        save_trusted_certs(&store).expect("save");
    }

    let disk_before = fs::read(paths.trusted_certs_file()).expect("read disk before");

    let mut reopened = ConfigStore::open(paths.clone()).expect("reopen");
    let outcome = tofu_verify(&mut reopened, &ep, SHA256_2).expect("verify mismatch");
    assert_eq!(
        outcome,
        TofuOutcome::Mismatch {
            expected_sha256: SHA256_1.to_owned()
        }
    );

    save_trusted_certs(&reopened).expect("save");
    let disk_after = fs::read(paths.trusted_certs_file()).expect("read disk after");
    assert_eq!(
        disk_before, disk_after,
        "TOFU mismatch must never modify persisted trusted certs file"
    );

    let data_dir = paths.trusted_certs_file().parent().unwrap().to_path_buf();
    for name in list_dir_names(&data_dir) {
        assert!(!name.contains(".tmp"), "stray temp file {name} found");
    }

    let reloaded = ConfigStore::open(paths).expect("reload");
    assert_eq!(
        tofu_get(&reloaded, &ep).expect("still original").sha256_hex,
        SHA256_1
    );
}

#[test]
fn e2e_t3_20_audio_master_gain_and_user_overrides_independent() {
    let (_dir, paths) = temp_paths();
    let srv = emumble_core::ServerId::new_v4();
    let k1 = user_override_key(srv.clone(), user_key_name("speaker_one").expect("s1"));
    let k2 = user_override_key(srv, user_key_name("speaker_two").expect("s2"));

    let mut store = ConfigStore::open(paths.clone()).expect("open");
    let mut audio = audio_settings(&store).clone();
    audio.master_output_gain = 1.65;
    set_audio_settings(&mut store, audio).expect("set master gain");
    set_user_override(&mut store, k1.clone(), 0.25, false).expect("set k1");
    set_user_override(&mut store, k2.clone(), 2.0, true).expect("set k2");

    // Out-of-bounds enforcement on both simultaneously
    let mut bad_audio = audio_settings(&store).clone();
    bad_audio.master_output_gain = 4.5;
    let res_audio = set_audio_settings(&mut store, bad_audio);
    let stored_master = audio_settings(&store).master_output_gain;
    assert!(
        res_audio.is_err() || ((0.0..=2.0).contains(&stored_master) && stored_master.is_finite())
    );

    let res_ovr = set_user_override(&mut store, k1.clone(), -0.5, false);
    let (stored_k1, _) = get_user_override(&store, &k1);
    assert!(res_ovr.is_err() || ((0.0..=2.0).contains(&stored_k1) && stored_k1.is_finite()));

    // Restore valid master gain if clamped during bad attempt, re-verify independence
    if res_audio.is_ok() {
        let mut reset_audio = audio_settings(&store).clone();
        reset_audio.master_output_gain = 1.65;
        set_audio_settings(&mut store, reset_audio).expect("restore 1.65");
    }
    if res_ovr.is_ok() {
        set_user_override(&mut store, k1.clone(), 0.25, false).expect("restore 0.25");
    }

    save_config(&store).expect("save config");
    save_user_overrides(&store).expect("save overrides");
    drop(store);

    let reopened = ConfigStore::open(paths).expect("reopen");
    assert!((audio_settings(&reopened).master_output_gain - 1.65).abs() < 1e-6);
    assert_eq!(get_user_override(&reopened, &k1), (0.25, false));
    assert_eq!(get_user_override(&reopened, &k2), (2.0, true));
}
