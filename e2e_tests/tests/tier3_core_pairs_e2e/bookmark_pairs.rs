use emumble_core::ConfigStore;

use crate::support_core::{
    IdentityKind, add_bookmark, bookmark_with_fields, delete_identity, get_bookmark, get_identity,
    get_user_override, list_bookmarks, new_bookmark, parse_identity_id, read_identity_bytes,
    remove_bookmark, reorder_bookmarks, save_all, set_user_override, store_managed_identity,
    temp_paths, update_bookmark, user_key_cert_hash, user_key_name, user_override_key,
};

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
