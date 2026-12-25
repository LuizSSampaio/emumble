use emumble_core::{ConfigStore, ServerId};

use crate::support_core::{
    add_bookmark, bookmark_with_fields, get_bookmark, list_bookmarks, new_bookmark,
    parse_identity_id, remove_bookmark, reorder_bookmarks, save_bookmarks, temp_paths,
    update_bookmark,
};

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
