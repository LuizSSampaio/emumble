mod identities_tofu;
mod settings_reload;

use emumble_core::config::ServerBookmark;
use emumble_core::{AppConfig, ConfigStore};

use crate::helpers::temp_host_paths;

#[test]
fn f12_to_f17_full_config_store_lifecycle_security_and_reload() {
    let (_dir, paths) = temp_host_paths();
    let mut store = ConfigStore::open(paths.clone()).expect("open empty store");

    // Verify clean defaults on empty directory (and no files created on open).
    assert!(!paths.config_file().exists());
    assert_eq!(store.app_config(), &AppConfig::default());
    assert!(store.bookmarks().is_empty());
    assert!(store.trusted_certs().is_empty());
    assert!(store.identities().is_empty());
    assert!(store.user_overrides().is_empty());

    // F12: Bookmarks CRUD, reorder, and secret redaction.
    let mut bm1 = ServerBookmark::new("Primary", "voice.example.org", "alice").expect("bm1");
    bm1.password = Some("bm-secret-pw".to_owned());
    bm1.access_tokens = vec!["bm-secret-tok".to_owned()];
    bm1.auto_connect = true;
    bm1.last_channel = Some(vec!["Root".to_owned(), "Squad".to_owned()]);
    let bm2 = ServerBookmark::new("Backup", "backup.example.org", "alice").expect("bm2");
    let bm3 = ServerBookmark::new("LAN", "127.0.0.1", "bob").expect("bm3");
    let id1 = bm1.id.clone();
    let id2 = bm2.id.clone();
    let id3 = bm3.id.clone();

    store.add_bookmark(bm1).expect("add bm1");
    store.add_bookmark(bm2).expect("add bm2");
    store.add_bookmark(bm3).expect("add bm3");
    store
        .reorder_bookmarks(&[id3.clone(), id1.clone(), id2.clone()])
        .expect("reorder");
    assert_eq!(
        store
            .bookmarks()
            .iter()
            .map(|b| b.id.clone())
            .collect::<Vec<_>>(),
        vec![id3.clone(), id1.clone(), id2.clone()]
    );
    store.move_bookmark(0, 2).expect("move 0->2");
    let removed_bm = store.remove_bookmark(&id3).expect("remove bm3");
    assert_eq!(removed_bm.id, id3);

    let (id_pem, id_p12, p12_bytes, pem_path) = identities_tofu::exercise_tofu_and_identities(
        &mut store,
        #[cfg(unix)]
        _dir.path(),
    );

    // Bind bookmark to imported identity.
    let mut updated_bm1 = store.bookmark(&id1).expect("bm1").clone();
    updated_bm1.identity_id = Some(id_pem.clone());
    store.update_bookmark(updated_bm1).expect("update bm1");

    settings_reload::exercise_settings_and_reload(
        store, &paths, &id_pem, &id_p12, &p12_bytes, &pem_path,
    );
}
