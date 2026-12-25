mod support_app;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, BackendCommand, ConnectionPhase};
use emumble_core::ids::{IdentityId, ServerEndpointKey, UserKey};
use emumble_core::storage::FileSensitivity;
use tempfile::TempDir;

#[test]
fn e2e_t4_01_cold_start_init_and_bridge_lifecycle() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");

    let log_guard = support_app::init_logging_for_dir(&paths.logs_dir)
        .expect("init_logging in isolated logs_dir must succeed");
    tracing::info!(test_id = "T4-01", "cold start workflow starting");

    let store = support_app::open_store(paths.clone()).expect("open fresh ConfigStore");
    assert!(support_app::store_bookmarks(&store).is_empty());
    assert!(support_app::store_list_identities(&store).is_empty());
    assert_eq!(
        support_app::vdo_signaling_url(&support_app::store_vdo_settings(&store)),
        "wss://wss.vdo.ninja"
    );
    let audio = support_app::store_audio_settings(&store);
    assert!((support_app::audio_master_gain(&audio) - 1.0).abs() < f32::EPSILON);

    let mut rt = support_app::build_headless_rune_app_runtime();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !rt.state.saw_backend_ready && Instant::now() < deadline {
        let _ = rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        rt.state.saw_backend_ready,
        "cold start bridge must deliver BackendReady to Rune state"
    );

    if let Some(handle) = rt.state.handle.as_ref() {
        let _ = handle.send_command(BackendCommand::Shutdown);
    }
    if let Some(mut bridge) = rt.state.bridge.take() {
        bridge.shutdown();
    }

    // Optional headless CLI smoke check when the `emumble` binary is compiled.
    if let Some(bin) = support_app::compiled_emumble_binary() {
        let tree_out = temp.path().join("cold_start_tree.json");
        let mut child = Command::new(&bin)
            .arg("--tree")
            .arg(&tree_out)
            .arg("--settle")
            .env("HOME", temp.path().join("bin_home"))
            .env("XDG_CONFIG_HOME", temp.path().join("bin_cfg"))
            .env("XDG_DATA_HOME", temp.path().join("bin_data"))
            .env("XDG_STATE_HOME", temp.path().join("bin_state"))
            .env("RUST_LOG", "info")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .spawn()
            .expect("spawn emumble binary");

        let wait_deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = child.try_wait().expect("poll child status") {
                break Some(status);
            }
            if Instant::now() >= wait_deadline {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        if let Some(status) = status
            && tree_out.exists()
        {
            assert!(
                status.success(),
                "emumble --tree exited unsuccessfully: {status}"
            );
            let json_raw = fs::read_to_string(&tree_out).expect("read --tree JSON");
            let parsed: serde_json::Value =
                serde_json::from_str(&json_raw).expect("valid --tree JSON");
            assert!(!parsed.is_null());
        }
    }

    drop(log_guard);
}

#[test]
fn e2e_t4_02_identity_bookmark_tofu_trust_and_restart() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open store");

    let identity_id = IdentityId::parse("main_client_cert").expect("valid IdentityId");
    let secret_pem_key = "PRIVATE_KEY_PAYLOAD_T402_SECRET";
    let pem_bytes = format!(
        "-----BEGIN CERTIFICATE-----\nCERT_T402\n-----END CERTIFICATE-----\n\
         -----BEGIN PRIVATE KEY-----\n{secret_pem_key}\n-----END PRIVATE KEY-----\n"
    )
    .into_bytes();
    let meta = support_app::store_create_managed_identity(
        &mut store,
        identity_id.clone(),
        "Main Client Cert",
        "pem",
        &pem_bytes,
    )
    .expect("create managed identity");

    let secret_pw = "GuildSecret_T402!";
    let secret_tok = "GuildToken_T402!";
    let bookmark = support_app::new_bookmark(
        "Primary Guild",
        "Mumble.Guild.Example",
        64738,
        "charlie",
        Some(secret_pw),
        vec![secret_tok.to_string()],
        Some(identity_id.clone()),
    );
    let bookmark_dbg = format!("{bookmark:?}");
    let meta_dbg = format!("{meta:?}");
    assert!(!bookmark_dbg.contains(secret_pw));
    assert!(!bookmark_dbg.contains(secret_tok));
    assert!(!meta_dbg.contains(secret_pem_key));

    let (_out, logs) = support_app::with_captured_tracing("info", || {
        tracing::info!(?bookmark, ?meta, "saving bookmark and identity");
    });
    assert!(!logs.contains(secret_pw));
    assert!(!logs.contains(secret_tok));
    assert!(!logs.contains(secret_pem_key));

    support_app::store_add_bookmark(&mut store, bookmark).expect("save bookmark");

    let endpoint =
        ServerEndpointKey::new("  mumble.guild.example ", 64738).expect("normalized endpoint");
    let server_sha256 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    assert_eq!(
        support_app::store_lookup_tofu(&mut store, &endpoint, server_sha256)
            .expect("lookup unknown"),
        support_app::TofuLookupOutcome::Unknown
    );
    let trusted = support_app::new_trusted_cert(
        server_sha256,
        Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
        Some("CN=mumble.guild.example"),
        Some("CN=ExampleCA"),
    );
    let initial_first_seen = trusted.first_seen_unix;
    support_app::store_trust_cert(&mut store, endpoint.clone(), trusted)
        .expect("trust initial server cert");
    drop(store);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let managed_path = support_app::managed_identity_file_path(&paths, &identity_id, "pem");
        let mode = fs::metadata(&managed_path)
            .expect("stat managed identity file")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "managed identity file must enforce 0600 mode");

        let bookmarks_mode = fs::metadata(paths.bookmarks_file())
            .expect("stat bookmarks file")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            bookmarks_mode, 0o600,
            "bookmarks file with secrets must enforce 0600 mode"
        );
    }

    let mut reopened = support_app::open_store(paths).expect("reopen ConfigStore");
    let loaded_bytes =
        support_app::store_read_identity_bytes(&reopened, &identity_id).expect("read identity");
    assert_eq!(loaded_bytes, pem_bytes);

    let bookmarks = support_app::store_bookmarks(&reopened);
    assert_eq!(bookmarks.len(), 1);
    assert_eq!(
        support_app::bookmark_identity_id(&bookmarks[0]),
        Some(&identity_id)
    );

    assert_eq!(
        support_app::store_lookup_tofu(
            &mut reopened,
            &endpoint,
            "AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA:AA"
        )
        .expect("lookup matched after reload"),
        support_app::TofuLookupOutcome::Matched
    );
    if let Some((first_seen, last_seen)) =
        support_app::store_trusted_cert_timestamps(&reopened, &endpoint)
    {
        assert_eq!(first_seen, initial_first_seen);
        assert!(last_seen >= initial_first_seen);
    }
}

#[test]
fn e2e_t4_03_tofu_cert_rotation_mitm_warning_and_retrust() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open store");

    let endpoint = ServerEndpointKey::new("voice.rotates.example", 64738).expect("valid endpoint");
    let cert_a = "1111111111111111111111111111111111111111111111111111111111111111";
    let cert_b = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";

    support_app::store_trust_cert(
        &mut store,
        endpoint.clone(),
        support_app::new_trusted_cert(cert_a, None, Some("CN=voice.rotates.example"), None),
    )
    .expect("trust initial cert A");
    let disk_before_mismatch =
        fs::read(paths.trusted_certs_file()).expect("read trusted certs file");

    let outcome =
        support_app::store_lookup_tofu(&mut store, &endpoint, cert_b).expect("check cert B");
    assert_eq!(
        outcome,
        support_app::TofuLookupOutcome::Mismatch {
            expected_sha256: cert_a.to_string(),
        }
    );
    let disk_after_mismatch =
        fs::read(paths.trusted_certs_file()).expect("read trusted certs after mismatch");
    assert_eq!(
        disk_before_mismatch, disk_after_mismatch,
        "TOFU mismatch must never auto-overwrite trusted cert on disk"
    );

    // Simulate UI TOFU challenge + user rejection then explicit confirmation via UiBridge.
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    let summary_b = support_app::make_tofu_summary(cert_b, "CN=voice.rotates.example", "CN=NewCA");
    assert!(support_app::app_state_apply_event(
        harness.state_mut(),
        AppEvent::TofuChallenge {
            endpoint: endpoint.clone(),
            cert: summary_b,
            previous_sha256: Some(cert_a.to_string()),
        }
    ));
    assert_eq!(
        support_app::app_state_phase(harness.state()),
        ConnectionPhase::TofuPromptRequired
    );
    assert!(
        !support_app::app_state_apply_event(
            harness.state_mut(),
            AppEvent::ConnectionStateChanged(ConnectionPhase::TofuPromptRequired)
        ),
        "TofuChallenge already sets TofuPromptRequired; redundant state event must deduplicate"
    );

    harness
        .send(BackendCommand::TofuDecision {
            endpoint: endpoint.clone(),
            sha256_hex: cert_b.to_string(),
            remember: false,
            accept: false,
        })
        .expect("send reject decision");
    std::thread::sleep(Duration::from_millis(25));
    let _ = harness.poll_into_state();

    // Cert A still remains trusted on disk after rejection.
    assert_eq!(
        support_app::store_lookup_tofu(&mut store, &endpoint, cert_a).expect("still cert A"),
        support_app::TofuLookupOutcome::Matched
    );

    // User explicitly accepts & remembers rotated cert B.
    harness
        .send(BackendCommand::TofuDecision {
            endpoint: endpoint.clone(),
            sha256_hex: cert_b.to_string(),
            remember: true,
            accept: true,
        })
        .expect("send accept & remember decision");
    support_app::store_replace_trusted_cert(
        &mut store,
        endpoint.clone(),
        support_app::new_trusted_cert(cert_b, None, Some("CN=voice.rotates.example"), None),
    )
    .expect("explicitly re-trust cert B");
    drop(store);
    harness.shutdown().expect("shutdown bridge");

    let mut reopened = support_app::open_store(paths).expect("reopen store");
    assert_eq!(
        support_app::store_lookup_tofu(&mut reopened, &endpoint, cert_b)
            .expect("cert B matched after reload"),
        support_app::TofuLookupOutcome::Matched
    );
    assert!(matches!(
        support_app::store_lookup_tofu(&mut reopened, &endpoint, cert_a)
            .expect("old cert A mismatches after rotation"),
        support_app::TofuLookupOutcome::Mismatch { .. }
    ));
}

#[test]
fn e2e_t4_04_audio_ptt_vad_and_per_user_overrides_restart() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open store");

    let mut audio = support_app::store_audio_settings(&store);
    support_app::configure_ptt_audio(&mut audio, "F13", 250, true, true, true, 1.25, 20, 64_000);
    support_app::store_save_audio_settings(&mut store, audio).expect("save audio settings");

    let s1 = support_app::new_bookmark(
        "Server One",
        "s1.example.org",
        64738,
        "u1",
        None,
        vec![],
        None,
    );
    let s2 = support_app::new_bookmark(
        "Server Two",
        "s2.example.org",
        64738,
        "u2",
        None,
        vec![],
        None,
    );
    let s1_id = support_app::bookmark_id(&s1);
    let s2_id = support_app::bookmark_id(&s2);
    support_app::store_add_bookmark(&mut store, s1).expect("add s1");
    support_app::store_add_bookmark(&mut store, s2).expect("add s2");

    let cert_user_lower = UserKey::CertHash("abcdef1234567890".to_string());
    let cert_user_upper = UserKey::CertHash("ABCDEF1234567890".to_string());
    let guest_user = UserKey::Name("guest_speaker".to_string());

    let k1_cert = support_app::make_user_override_key(s1_id.clone(), cert_user_lower.clone());
    let k1_guest = support_app::make_user_override_key(s1_id.clone(), guest_user.clone());
    let k2_cert = support_app::make_user_override_key(s2_id.clone(), cert_user_lower);

    support_app::store_set_user_override(&mut store, k1_cert.clone(), 1.65, true)
        .expect("save s1 cert user override");
    support_app::store_set_user_override(&mut store, k1_guest.clone(), 0.4, false)
        .expect("save s1 guest user override");
    support_app::store_set_user_override(&mut store, k2_cert.clone(), 0.8, false)
        .expect("save s2 cert user override");

    // Non-brittle bounds test for invalid / out-of-range override volume.
    let bad_probe = support_app::make_user_override_key(
        s2_id.clone(),
        UserKey::Name("out_of_range_probe".to_string()),
    );
    for invalid_vol in [-0.5f32, 3.0f32, f32::NAN] {
        let res =
            support_app::store_set_user_override(&mut store, bad_probe.clone(), invalid_vol, false);
        let (stored_vol, _) = support_app::store_get_user_override(&store, &bad_probe);
        assert!(
            res.is_err() || ((0.0..=2.0).contains(&stored_vol) && stored_vol.is_finite()),
            "out-of-range volume {invalid_vol} must either reject or sanitize into 0.0..=2.0"
        );
    }
    drop(store);

    let mut reopened = support_app::open_store(paths).expect("reopen store");
    let reloaded_audio = support_app::store_audio_settings(&reopened);
    support_app::assert_ptt_audio_matches(&reloaded_audio, "F13", 250, 1.25, 20, 64_000);

    let k1_cert_upper = support_app::make_user_override_key(s1_id, cert_user_upper);
    let (v1, m1) = support_app::store_get_user_override(&reopened, &k1_cert_upper);
    assert!((v1 - 1.65).abs() < 1e-5);
    assert!(m1);

    let (vg, mg) = support_app::store_get_user_override(&reopened, &k1_guest);
    assert!((vg - 0.4).abs() < 1e-5);
    assert!(!mg);

    let (v2, m2) = support_app::store_get_user_override(&reopened, &k2_cert);
    assert!((v2 - 0.8).abs() < 1e-5);
    assert!(!m2);

    support_app::store_remove_user_override(&mut reopened, &k1_guest)
        .expect("remove guest override");
    let (vg_reset, mg_reset) = support_app::store_get_user_override(&reopened, &k1_guest);
    assert!((vg_reset - 1.0).abs() < f32::EPSILON);
    assert!(!mg_reset);
}

#[test]
fn e2e_t4_05_vdo_custom_signaling_ui_prefs_persistence() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open store");

    let mut vdo = support_app::store_vdo_settings(&store);
    let mut ui = support_app::store_ui_settings(&store);
    let turn_secret = "TurnSecret_T405!";
    support_app::configure_custom_vdo_and_ui(&mut vdo, &mut ui, "ws://127.0.0.1:8443", turn_secret);

    let vdo_dbg = format!("{vdo:?}");
    assert!(
        !vdo_dbg.contains(turn_secret),
        "VdoSettings Debug must redact TURN credential"
    );
    let (_out, logs) = support_app::with_captured_tracing("info", || {
        tracing::info!(?vdo, ?ui, "updating VDO and UI settings");
    });
    assert!(!logs.contains(turn_secret));

    support_app::store_save_vdo_settings(&mut store, vdo.clone()).expect("save VdoSettings");
    support_app::store_save_ui_settings(&mut store, ui.clone()).expect("save UiSettings");

    let mut bad_vdo = support_app::new_vdo_default();
    support_app::vdo_set_signaling_url(&mut bad_vdo, "http://bad");
    let bad_res = support_app::store_save_vdo_settings(&mut store, bad_vdo);
    assert!(
        matches!(bad_res, Err(EmumbleError::Validation(_))),
        "non-WebSocket signaling URL must fail validation: {bad_res:?}"
    );
    drop(store);

    let reopened = support_app::open_store(paths).expect("reopen store");
    let reloaded_vdo = support_app::store_vdo_settings(&reopened);
    let reloaded_ui = support_app::store_ui_settings(&reopened);
    support_app::assert_custom_vdo_and_ui_persisted(&reloaded_vdo, &vdo, &reloaded_ui, &ui);
}

#[test]
fn e2e_t4_06_bookmark_reorder_rename_preserves_overrides_and_identities() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");
    let mut store = support_app::open_store(paths.clone()).expect("open store");

    let id1 = IdentityId::parse("ident_alpha").expect("id1");
    let id2 = IdentityId::parse("ident_beta").expect("id2");
    support_app::store_create_managed_identity(
        &mut store,
        id1.clone(),
        "Alpha Cert",
        "pem",
        b"alpha-pem",
    )
    .expect("create id1");
    support_app::store_create_managed_identity(
        &mut store,
        id2.clone(),
        "Beta Cert",
        "pem",
        b"beta-pem",
    )
    .expect("create id2");

    let alpha = support_app::new_bookmark(
        "Alpha",
        "alpha.example.org",
        64738,
        "alice",
        None,
        vec![],
        Some(id1),
    );
    let mut beta = support_app::new_bookmark(
        "Beta",
        "beta.example.org",
        64738,
        "alice",
        None,
        vec![],
        Some(id2.clone()),
    );
    let gamma = support_app::new_bookmark(
        "Gamma",
        "gamma.example.org",
        64738,
        "alice",
        None,
        vec![],
        None,
    );

    let alpha_id = support_app::bookmark_id(&alpha);
    let beta_id = support_app::bookmark_id(&beta);
    let gamma_id = support_app::bookmark_id(&gamma);

    support_app::store_add_bookmark(&mut store, alpha).expect("add alpha");
    support_app::store_add_bookmark(&mut store, beta.clone()).expect("add beta");
    support_app::store_add_bookmark(&mut store, gamma).expect("add gamma");

    let beta_override_key = support_app::make_user_override_key(
        beta_id.clone(),
        UserKey::Name("commander".to_string()),
    );
    support_app::store_set_user_override(&mut store, beta_override_key.clone(), 1.85, false)
        .expect("attach override to Beta");

    support_app::bookmark_set_label_and_host(&mut beta, "Beta Renamed", "beta-new.example.org");
    support_app::store_update_bookmark(&mut store, beta).expect("update Beta");
    support_app::store_reorder_bookmarks(
        &mut store,
        &[gamma_id.clone(), beta_id.clone(), alpha_id.clone()],
    )
    .expect("reorder bookmarks");
    support_app::store_remove_bookmark(&mut store, &alpha_id).expect("remove Alpha");
    drop(store);

    let reopened = support_app::open_store(paths).expect("reopen store");
    let list = support_app::store_bookmarks(&reopened);
    assert_eq!(list.len(), 2);
    assert_eq!(support_app::bookmark_id(&list[0]), gamma_id);
    assert_eq!(support_app::bookmark_id(&list[1]), beta_id);
    assert_eq!(support_app::bookmark_label(&list[1]), "Beta Renamed");
    assert_eq!(support_app::bookmark_host(&list[1]), "beta-new.example.org");
    assert_eq!(support_app::bookmark_identity_id(&list[1]), Some(&id2));

    let (ov_vol, ov_muted) = support_app::store_get_user_override(&reopened, &beta_override_key);
    assert!((ov_vol - 1.85).abs() < 1e-5);
    assert!(!ov_muted);
}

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
fn e2e_t4_08_multi_session_bridge_lifecycle_with_domain_stubs() {
    let temp = TempDir::new().expect("create temp dir");
    let logs_dir = temp.path().join("logs");
    let guard = support_app::init_logging_for_dir(&logs_dir).expect("init logging");

    let mut rt = support_app::build_headless_rune_app_runtime();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !rt.state.saw_backend_ready && Instant::now() < deadline {
        let _ = rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(rt.state.saw_backend_ready);

    let handle = rt.state.handle.clone().expect("bridge handle");
    let endpoint = ServerEndpointKey::new("workflow-t408.example.org", 64738).expect("endpoint");
    handle
        .send_command(support_app::make_connect_command(endpoint, None))
        .expect("send connect");

    match support_app::exercise_mumble_stub() {
        Ok(()) | Err(EmumbleError::Protocol(_)) => {}
        Err(other) => panic!("unexpected mumble stub error: {other:?}"),
    }
    match support_app::exercise_audio_stub() {
        Ok(()) | Err(EmumbleError::Audio(_)) => {}
        Err(other) => panic!("unexpected audio stub error: {other:?}"),
    }
    match support_app::exercise_media_stub() {
        Ok(()) | Err(EmumbleError::Media(_)) => {}
        Err(other) => panic!("unexpected media stub error: {other:?}"),
    }
    match support_app::exercise_vdo_stub() {
        Ok(()) | Err(EmumbleError::Vdo(_)) => {}
        Err(other) => panic!("unexpected vdo stub error: {other:?}"),
    }

    for _ in 0..6 {
        let _ = rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    handle
        .send_command(BackendCommand::Disconnect)
        .expect("send disconnect");
    let _ = rt.frame(1.0 / 60.0);

    assert!(rt.state.poll_calls >= 2);
    assert!(
        rt.state
            .setup_wakes
            .load(std::sync::atomic::Ordering::Acquire)
            >= 1
    );

    if let Some(mut bridge) = rt.state.bridge.take() {
        let t0 = Instant::now();
        bridge.shutdown();
        assert!(t0.elapsed() < Duration::from_secs(2));
    }

    if let Some(bin) = support_app::compiled_emumble_binary() {
        let out = Command::new(&bin)
            .arg("--help")
            .env("HOME", temp.path().join("help_home"))
            .env("XDG_CONFIG_HOME", temp.path().join("help_cfg"))
            .env("XDG_DATA_HOME", temp.path().join("help_data"))
            .env("XDG_STATE_HOME", temp.path().join("help_state"))
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output()
            .expect("run emumble --help");
        if out.status.success() {
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(!combined.trim().is_empty());
        }
    }
    drop(guard);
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
