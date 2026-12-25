use emumble_core::{ConfigStore, EmumbleError, ServerId};

use crate::support_core::{
    add_bookmark, assert_unix_mode, bookmark_with_fields, get_bookmark, list_bookmarks,
    new_bookmark, remove_bookmark, reorder_bookmarks, save_bookmarks, temp_paths, update_bookmark,
};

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
