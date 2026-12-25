use std::fs;

use emumble_core::{ConfigStore, EmumbleError, ServerEndpointKey, ServerId};

use crate::support_core::{
    IdentityKind, TofuCertInput, VdoPresetKind, add_bookmark, audio_settings, get_user_override,
    list_identities, make_turn_server, new_bookmark, parse_identity_id, remove_doc_keys, save_all,
    save_bookmarks, save_config, set_audio_settings, set_user_override, set_vdo_preset,
    set_vdo_settings, snapshot_store_files, store_managed_identity, temp_paths, tofu_get,
    tofu_trust_first, user_key_name, user_override_key, vdo_preset, vdo_settings,
};

#[test]
fn e2e_t2_f17_01_vdo_invalid_signaling_url_rejected() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open");

    for bad_url in [
        "",
        "   ",
        "http://vdo.ninja",
        "https://vdo.ninja",
        "ftp://bad",
    ] {
        let mut vdo = vdo_settings(&store).clone();
        vdo.signaling_url = bad_url.to_owned();
        let res = set_vdo_settings(&mut store, vdo);
        assert!(
            matches!(res, Err(EmumbleError::Validation(_))),
            "invalid signaling_url {bad_url:?} must fail validation, got {res:?}"
        );
    }

    for good_url in ["wss://wss.vdo.ninja", "ws://127.0.0.1:8443/signal"] {
        let mut vdo = vdo_settings(&store).clone();
        vdo.signaling_url = good_url.to_owned();
        set_vdo_settings(&mut store, vdo).unwrap_or_else(|e| {
            panic!("valid signaling_url {good_url:?} must succeed, got {e:?}");
        });
    }
}

#[test]
fn e2e_t2_f17_02_vdo_debug_redacts_turn_credentials() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths).expect("open");

    let secret_cred = "TopSecretTurnCredential!88";
    let mut vdo = vdo_settings(&store).clone();
    vdo.turn_servers = vec![make_turn_server(
        "turn:relay.example.org:3478",
        "relay_user",
        secret_cred,
    )];

    let vdo_dbg = format!("{vdo:?}");
    assert!(
        !vdo_dbg.contains(secret_cred),
        "VdoSettings Debug must redact TURN credential"
    );

    set_vdo_settings(&mut store, vdo).expect("set vdo");
    let store_dbg = format!("{store:?}");
    assert!(
        !store_dbg.contains(secret_cred),
        "ConfigStore Debug must redact TURN credential"
    );
}

#[test]
fn e2e_t2_f17_03_vdo_custom_preset_zero_bitrate_validated() {
    let (_dir, paths) = temp_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open");
    let mut vdo = vdo_settings(&store).clone();
    set_vdo_preset(&mut vdo, VdoPresetKind::Custom { bitrate_kbps: 0 });

    match set_vdo_settings(&mut store, vdo) {
        Err(EmumbleError::Validation(_)) => {}
        Ok(()) => {
            save_config(&store).expect("save");
            let reopened = ConfigStore::open(paths).expect("reopen");
            assert!(matches!(
                vdo_preset(vdo_settings(&reopened)),
                VdoPresetKind::Custom { .. }
            ));
        }
        Err(other) => panic!("unexpected error for Custom 0 kbps: {other:?}"),
    }
}

#[test]
fn e2e_t2_f17_04_missing_vdo_or_ui_sections_default() {
    let (_dir, paths) = temp_paths();
    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let mut audio = audio_settings(&store).clone();
        audio.master_output_gain = 1.15;
        set_audio_settings(&mut store, audio).expect("set audio");
        save_config(&store).expect("save");
    }

    remove_doc_keys(&paths.config_file(), &["vdo", "ui"]);

    let reopened = ConfigStore::open(paths).expect("reopen with missing vdo/ui sections");
    assert_eq!(vdo_settings(&reopened).signaling_url, "wss://wss.vdo.ninja");
    assert!((audio_settings(&reopened).master_output_gain - 1.15).abs() < 1e-6);
}

#[test]
fn e2e_t2_f17_05_saving_one_domain_leaves_siblings_untouched() {
    let (_dir, paths) = temp_paths();
    let ep = ServerEndpointKey::new("isolated.example.org", 64738).expect("ep");
    let ident_id = parse_identity_id("sibling-cert").expect("id");
    let ovr_key = user_override_key(
        ServerId::new_v4(),
        user_key_name("sibling_user").expect("u"),
    );

    let mut store = ConfigStore::open(paths.clone()).expect("open");
    add_bookmark(
        &mut store,
        new_bookmark("Initial", "init.example.org", "u").expect("bmk"),
    )
    .expect("add bmk");
    tofu_trust_first(
        &mut store,
        ep.clone(),
        TofuCertInput {
            sha256_hex: &"aa".repeat(32),
            sha1_hex: None,
            subject: Some("CN=isolated"),
            issuer: None,
            valid_from: None,
            valid_until: None,
        },
    )
    .expect("trust");
    store_managed_identity(
        &mut store,
        ident_id.clone(),
        "Sibling",
        IdentityKind::Pem,
        b"PEM-BYTES",
        None,
    )
    .expect("add ident");
    set_user_override(&mut store, ovr_key.clone(), 0.75, true).expect("set override");
    save_all(&store).expect("save all");

    let before = snapshot_store_files(&paths);

    // Mutate and save ONLY bookmarks
    add_bookmark(
        &mut store,
        new_bookmark("Second", "second.example.org", "u2").expect("bmk2"),
    )
    .expect("add bmk2");
    save_bookmarks(&store).expect("save bookmarks only");

    let after = snapshot_store_files(&paths);
    assert_ne!(
        before.get(&paths.bookmarks_file()),
        after.get(&paths.bookmarks_file()),
        "bookmarks file should have updated"
    );
    for sibling in [
        paths.config_file(),
        paths.trusted_certs_file(),
        paths.identities_file(),
        paths.user_overrides_file(),
    ] {
        assert_eq!(
            fs::read(&sibling).ok(),
            before.get(&sibling).and_then(|v| v.clone()),
            "sibling store {} must remain byte-for-byte untouched when saving bookmarks",
            sibling.display()
        );
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    assert!(tofu_get(&reopened, &ep).is_some());
    assert_eq!(list_identities(&reopened).len(), 1);
    assert_eq!(get_user_override(&reopened, &ovr_key), (0.75, true));
}
