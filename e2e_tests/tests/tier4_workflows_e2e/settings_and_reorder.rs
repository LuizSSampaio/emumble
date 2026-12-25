use emumble_core::error::EmumbleError;
use emumble_core::ids::{IdentityId, UserKey};
use tempfile::TempDir;

use crate::support_app;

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
