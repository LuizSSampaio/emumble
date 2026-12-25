use emumble_core::{ConfigStore, ServerId};

use crate::support_core::{
    get_user_override, get_user_override_entry, remove_user_override, save_user_overrides,
    set_user_override, temp_paths, user_key_cert_hash, user_key_name, user_override_key,
};

#[test]
fn e2e_t1_f16_01_absent_override_yields_default() {
    let (_dir, paths) = temp_paths();
    let store = ConfigStore::open(paths).expect("open");

    let srv = ServerId::new_v4();
    let user = user_key_name("unseen_user").expect("name");
    let key = user_override_key(srv, user);

    assert!(get_user_override_entry(&store, &key).is_none());
    let (vol, muted) = get_user_override(&store, &key);
    assert!((vol - 1.0).abs() < 1e-6);
    assert!(!muted);
}

#[test]
fn e2e_t1_f16_02_cert_hash_override_persists() {
    let (_dir, paths) = temp_paths();
    let srv = ServerId::new_v4();
    let user = user_key_cert_hash("0123456789abcdef0123456789abcdef01234567").expect("hash");
    let key = user_override_key(srv, user);

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, key.clone(), 1.5, true).expect("set override");
        save_user_overrides(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    let (vol, muted) = get_user_override(&reopened, &key);
    assert!((vol - 1.5).abs() < 1e-6);
    assert!(muted);
}

#[test]
fn e2e_t1_f16_03_name_vs_cert_hash_keys_isolated() {
    let (_dir, paths) = temp_paths();
    let srv = ServerId::new_v4();
    let k_name = user_override_key(srv.clone(), user_key_name("guest").expect("name"));
    let k_cert_a = user_override_key(
        srv.clone(),
        user_key_cert_hash("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").expect("hash a"),
    );
    let k_cert_b = user_override_key(
        srv,
        user_key_cert_hash("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb").expect("hash b"),
    );

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, k_name.clone(), 0.4, true).expect("set name");
        set_user_override(&mut store, k_cert_a.clone(), 1.75, false).expect("set cert a");
        save_user_overrides(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    assert_eq!(get_user_override(&reopened, &k_name), (0.4, true));
    assert_eq!(get_user_override(&reopened, &k_cert_a), (1.75, false));
    assert_eq!(get_user_override(&reopened, &k_cert_b), (1.0, false));
}

#[test]
fn e2e_t1_f16_04_multi_server_overrides_isolated() {
    let (_dir, paths) = temp_paths();
    let srv_1 = ServerId::new_v4();
    let srv_2 = ServerId::new_v4();
    let user = user_key_cert_hash("abcdef0123456789").expect("hash");

    let key_1 = user_override_key(srv_1, user.clone());
    let key_2 = user_override_key(srv_2, user);

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, key_1.clone(), 0.25, true).expect("srv 1");
        set_user_override(&mut store, key_2.clone(), 1.9, false).expect("srv 2");
        save_user_overrides(&store).expect("save");
    }

    let reopened = ConfigStore::open(paths).expect("reopen");
    let (v1, m1) = get_user_override(&reopened, &key_1);
    let (v2, m2) = get_user_override(&reopened, &key_2);
    assert!((v1 - 0.25).abs() < 1e-6 && m1);
    assert!((v2 - 1.9).abs() < 1e-6 && !m2);
}

#[test]
fn e2e_t1_f16_05_remove_override_reverts_default() {
    let (_dir, paths) = temp_paths();
    let key = user_override_key(ServerId::new_v4(), user_key_name("alice").expect("name"));

    {
        let mut store = ConfigStore::open(paths.clone()).expect("open");
        set_user_override(&mut store, key.clone(), 0.6, true).expect("set");
        save_user_overrides(&store).expect("save");
    }

    {
        let mut reopened = ConfigStore::open(paths.clone()).expect("reopen");
        assert_eq!(get_user_override(&reopened, &key), (0.6, true));
        remove_user_override(&mut reopened, &key).expect("remove");
        save_user_overrides(&reopened).expect("save after remove");
    }

    let final_store = ConfigStore::open(paths).expect("reopen after remove");
    assert_eq!(get_user_override(&final_store, &key), (1.0, false));
}
