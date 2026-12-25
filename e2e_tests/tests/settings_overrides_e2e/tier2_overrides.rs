use emumble_core::{ConfigStore, EmumbleError, ServerId};

use crate::support_core::{
    get_user_override, save_user_overrides, set_user_override, temp_paths, user_key_cert_hash,
    user_key_name, user_override_key,
};

#[test]
fn e2e_t2_f16_01_override_volume_nan_inf_handled() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let (_dir, paths) = temp_paths();
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let key = user_override_key(ServerId::new_v4(), user_key_name("tester").expect("name"));

        let res = set_user_override(&mut store, key.clone(), bad, false);
        let (v, _) = get_user_override(&store, &key);
        assert!(
            res.is_err() || ((0.0..=2.0).contains(&v) && v.is_finite()),
            "override volume {bad:?} must be rejected or sanitized, got res={res:?}, v={v}"
        );

        if res.is_ok() {
            save_user_overrides(&store).expect("save");
            let reopened = ConfigStore::open(paths).expect("reopen");
            let (reloaded, _) = get_user_override(&reopened, &key);
            assert!((0.0..=2.0).contains(&reloaded) && reloaded.is_finite());
        }
    }
}

#[test]
fn e2e_t2_f16_02_override_volume_out_of_bounds_clamped_or_rejected() {
    for out_of_range in [-1.0f32, -0.01, 2.05, 3.0] {
        let (_dir, paths) = temp_paths();
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        let key = user_override_key(ServerId::new_v4(), user_key_name("tester").expect("name"));

        let res = set_user_override(&mut store, key.clone(), out_of_range, true);
        let (v, _) = get_user_override(&store, &key);
        assert!(
            res.is_err() || ((0.0..=2.0).contains(&v) && v.is_finite()),
            "override volume {out_of_range} must be rejected or clamped to 0.0..=2.0, got res={res:?}, v={v}"
        );

        if res.is_ok() {
            save_user_overrides(&store).expect("save");
            let reopened = ConfigStore::open(paths).expect("reopen");
            let (reloaded, _) = get_user_override(&reopened, &key);
            assert!((0.0..=2.0).contains(&reloaded) && reloaded.is_finite());
        }
    }
}

#[test]
fn e2e_t2_f16_03_override_boundary_volume_and_mute_independent() {
    let (_dir, paths) = temp_paths();
    let srv = ServerId::new_v4();
    let k_zero_unmuted = user_override_key(srv.clone(), user_key_name("quiet").expect("q"));
    let k_max_muted = user_override_key(srv, user_key_name("loud_muted").expect("l"));

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, k_zero_unmuted.clone(), 0.0, false).expect("0.0 unmuted");
        set_user_override(&mut store, k_max_muted.clone(), 2.0, true).expect("2.0 muted");
        save_user_overrides(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    assert_eq!(get_user_override(&reopened, &k_zero_unmuted), (0.0, false));
    assert_eq!(get_user_override(&reopened, &k_max_muted), (2.0, true));
}

#[test]
fn e2e_t2_f16_04_override_empty_user_key_rejected() {
    assert!(matches!(
        user_key_name(""),
        Err(EmumbleError::Validation(_))
    ));
    assert!(matches!(
        user_key_name("   "),
        Err(EmumbleError::Validation(_))
    ));
    assert!(matches!(
        user_key_cert_hash(""),
        Err(EmumbleError::Validation(_))
    ));
}

#[test]
fn e2e_t2_f16_05_override_cert_hash_case_insensitive_lookup() {
    let (_dir, paths) = temp_paths();
    let srv = ServerId::new_v4();
    let upper = user_override_key(
        srv.clone(),
        user_key_cert_hash("AABBCCDDEEFF00112233445566778899").expect("upper"),
    );
    let lower = user_override_key(
        srv,
        user_key_cert_hash("aabbccddeeff00112233445566778899").expect("lower"),
    );

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, upper, 1.35, true).expect("set upper");
        save_user_overrides(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    let (v, m) = get_user_override(&reopened, &lower);
    assert!((v - 1.35).abs() < 1e-6);
    assert!(m);
}
