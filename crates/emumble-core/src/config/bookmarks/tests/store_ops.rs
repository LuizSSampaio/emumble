use super::super::{BookmarksStore, DEFAULT_MUMBLE_PORT};
use super::make_bookmark;
use crate::error::EmumbleError;
use crate::ids::{ServerEndpointKey, ServerId};

#[test]
fn crud_reorder_and_move_index_are_atomic() {
    let mut store = BookmarksStore::new();
    assert!(store.is_empty());
    assert_eq!(store.len(), 0);
    assert!(store.reorder_by_ids(&[]).is_ok());
    assert!(store.move_index(0, 0).is_err());

    let id1 = ServerId::parse("s1").expect("s1");
    let id2 = ServerId::parse("s2").expect("s2");
    let id3 = ServerId::parse("s3").expect("s3");
    let missing = ServerId::parse("missing").expect("missing");

    store
        .add(make_bookmark("s1", "One", "one.test"))
        .expect("add s1");
    store
        .add(make_bookmark("s2", "Two", "two.test"))
        .expect("add s2");
    store
        .add(make_bookmark("s3", "Three", "three.test"))
        .expect("add s3");
    assert_eq!(store.len(), 3);
    assert_eq!(store.list().len(), 3);
    assert_eq!(store.as_slice()[1].id, id2);

    // Duplicate id and invalid host fail atomically.
    assert!(matches!(
        store.add(make_bookmark("s2", "Dup", "dup.test")),
        Err(EmumbleError::Validation(_))
    ));
    assert!(matches!(
        store.add(make_bookmark("s4", "Bad", "bad host")),
        Err(EmumbleError::Validation(_))
    ));
    assert_eq!(store.len(), 3);

    // Update preserves position; invalid/missing update leaves store untouched.
    let mut updated = make_bookmark("s2", "Two Updated", "two2.test");
    updated.port = 12345;
    store.update(updated.clone()).expect("update s2");
    assert_eq!(store.as_slice()[1], updated);
    assert!(matches!(
        store.update(make_bookmark("missing", "X", "x.test")),
        Err(EmumbleError::NotFound(_))
    ));
    let mut bad_update = make_bookmark("s2", "Bad", "two2.test");
    bad_update.port = 0;
    assert!(matches!(
        store.update(bad_update),
        Err(EmumbleError::Validation(_))
    ));
    assert_eq!(store.get(&id2).expect("s2").label, "Two Updated");

    // reorder_by_ids failure cases preserve exact order.
    let ids =
        |s: &BookmarksStore| -> Vec<ServerId> { s.list().iter().map(|b| b.id.clone()).collect() };
    assert!(matches!(
        store.reorder_by_ids(&[id1.clone(), id2.clone()]),
        Err(EmumbleError::Validation(_))
    ));
    assert!(matches!(
        store.reorder_by_ids(&[id1.clone(), id2.clone(), id2.clone()]),
        Err(EmumbleError::Validation(_))
    ));
    assert!(matches!(
        store.reorder_by_ids(&[id1.clone(), id2.clone(), missing.clone()]),
        Err(EmumbleError::NotFound(_))
    ));
    assert_eq!(ids(&store), vec![id1.clone(), id2.clone(), id3.clone()]);

    // Valid reorder.
    store
        .reorder_by_ids(&[id3.clone(), id1.clone(), id2.clone()])
        .expect("reorder");
    assert_eq!(ids(&store), vec![id3.clone(), id1.clone(), id2.clone()]);

    // move_index cases.
    store.move_index(0, 2).expect("move 0->2");
    assert_eq!(ids(&store), vec![id1.clone(), id2.clone(), id3.clone()]);
    store.move_index(2, 0).expect("move 2->0");
    assert_eq!(ids(&store), vec![id3.clone(), id1.clone(), id2.clone()]);
    store.move_index(1, 2).expect("move 1->2");
    assert_eq!(ids(&store), vec![id3.clone(), id2.clone(), id1.clone()]);
    store.move_index(0, 1).expect("move 0->1");
    assert_eq!(ids(&store), vec![id2.clone(), id3.clone(), id1.clone()]);
    store.move_index(1, 1).expect("move noop");
    assert_eq!(ids(&store), vec![id2.clone(), id3.clone(), id1.clone()]);
    assert!(matches!(
        store.move_index(3, 0),
        Err(EmumbleError::Validation(_))
    ));
    assert!(matches!(
        store.move_index(0, 3),
        Err(EmumbleError::Validation(_))
    ));

    // remove preserves relative order.
    let removed = store.remove(&id3).expect("remove s3");
    assert_eq!(removed.id, id3);
    assert_eq!(ids(&store), vec![id2, id1]);
    assert!(matches!(
        store.remove(&missing),
        Err(EmumbleError::NotFound(_))
    ));
}

#[test]
fn save_and_load_roundtrip_and_endpoint_key() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let path = tmp.path().join("bookmarks.toml");

    let mut store = BookmarksStore::new();
    let mut bm = make_bookmark("srv-1", "Main", "  Example.COM  ");
    bm.password = Some("pw".to_owned());
    store.add(bm.clone()).expect("add");
    assert_eq!(
        bm.endpoint_key().expect("endpoint_key"),
        ServerEndpointKey::new("example.com", DEFAULT_MUMBLE_PORT).expect("key")
    );

    let v6 = make_bookmark("srv-v6", "V6", "[2001:0DB8::1]");
    assert_eq!(
        v6.endpoint_key().expect("v6 key").to_string(),
        "[2001:db8::1]:64738"
    );
    store.add(v6).expect("add v6");

    store.save_to_path(&path).expect("save bookmarks");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let loaded = BookmarksStore::load_from_path(&path).expect("load bookmarks");
    assert!(loaded.existed);
    assert!(!loaded.migrated);
    assert_eq!(loaded.value, store);
}
