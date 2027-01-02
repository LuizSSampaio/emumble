use std::path::Path;

use super::{BookmarksFile, BookmarksStore, DEFAULT_MUMBLE_PORT, ServerBookmark, ServerCredential};
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::error::EmumbleError;
use crate::ids::{IdentityId, ServerEndpointKey, ServerId};

fn make_bookmark(id: &str, label: &str, host: &str) -> ServerBookmark {
    ServerBookmark {
        id: ServerId::parse(id).expect("valid id"),
        label: label.to_owned(),
        host: host.to_owned(),
        port: DEFAULT_MUMBLE_PORT,
        username: "alice".to_owned(),
        password: None,
        saved_credentials: Vec::new(),
        access_tokens: Vec::new(),
        identity_id: None,
        auto_connect: false,
        last_channel: None,
    }
}

#[test]
fn default_port_and_bookmark_new_defaults() {
    assert_eq!(DEFAULT_MUMBLE_PORT, 64738);
    let bm = ServerBookmark::new("Main", "mumble.example.com", "alice").expect("new bookmark");
    assert_eq!(bm.port, DEFAULT_MUMBLE_PORT);
    assert_eq!(bm.label, "Main");
    assert_eq!(bm.host, "mumble.example.com");
    assert_eq!(bm.username, "alice");
    assert_eq!(bm.password, None);
    assert!(bm.access_tokens.is_empty());
    assert_eq!(bm.identity_id, None);
    assert!(!bm.auto_connect);
    assert_eq!(bm.last_channel, None);

    assert!(ServerBookmark::new("Bad", "   ", "alice").is_err());
    assert!(ServerBookmark::new("Bad\n", "example.com", "alice").is_err());
    assert!(ServerBookmark::new("Bad", "example.com", "alice\0").is_err());
}

#[test]
fn full_toml_and_json_roundtrip_and_option_omission() {
    let mut store = BookmarksStore::new();
    let mut full = make_bookmark("srv-1", "Café 🎙️ Server", "Example.COM");
    full.port = 1;
    full.username = "Usuário_Ü".to_owned();
    full.password = Some("s3cr3t-pw".to_owned());
    full.access_tokens = vec!["tok-a".to_owned(), "tok-b".to_owned()];
    full.identity_id = Some(IdentityId::parse("desktop-1").expect("valid identity id"));
    full.auto_connect = true;
    full.last_channel = Some(vec!["Root".to_owned(), "Lobby/A".to_owned()]);

    let mut empty_chan = make_bookmark("srv-2", "日本語サーバー", "[::1]");
    empty_chan.port = 65535;
    empty_chan.last_channel = Some(Vec::new());

    let minimal = make_bookmark("srv-3", "Minimal", "127.0.0.1");

    store.add(full).expect("add full");
    store.add(empty_chan).expect("add empty_chan");
    store.add(minimal).expect("add minimal");

    let toml_text = store
        .to_toml_string(Path::new("bookmarks.toml"))
        .expect("serialize toml");
    let ver_pos = toml_text
        .find("schema_version = 1")
        .expect("version header");
    let bm_pos = toml_text.find("[[bookmarks]]").expect("bookmarks table");
    assert!(ver_pos < bm_pos, "toml_text=\n{toml_text}");

    let loaded = BookmarksStore::from_toml_str(&toml_text, Path::new("bookmarks.toml"))
        .expect("deserialize toml");
    assert!(!loaded.migrated);
    assert_eq!(loaded.value, store);

    let mut only_min = BookmarksStore::new();
    only_min
        .add(make_bookmark("srv-min", "Min", "example.com"))
        .expect("add min");
    let min_toml = only_min
        .to_toml_string(Path::new("bookmarks.toml"))
        .expect("min toml");
    assert!(!min_toml.contains("password"), "min_toml=\n{min_toml}");
    assert!(!min_toml.contains("identity_id"), "min_toml=\n{min_toml}");
    assert!(!min_toml.contains("last_channel"), "min_toml=\n{min_toml}");

    let min_json = serde_json::to_string(only_min.as_file()).expect("min json");
    assert!(!min_json.contains("password"), "min_json={min_json}");
    assert!(!min_json.contains("identity_id"), "min_json={min_json}");
    assert!(!min_json.contains("last_channel"), "min_json={min_json}");

    let json_full = serde_json::to_string(store.as_file()).expect("json full");
    let decoded_file: BookmarksFile = serde_json::from_str(&json_full).expect("decode json full");
    assert_eq!(decoded_file, *store.as_file());
}

#[test]
fn v0_migration_defaults_unknown_fields_and_invalid_loads() {
    let v0 = "[[bookmarks]]\nid = \"srv-a\"\nhost = \"voice.example.com\"\nfuture = true\n";
    let loaded = BookmarksStore::from_toml_str(v0, Path::new("bookmarks.toml"))
        .expect("v0 bookmark migrates");
    assert!(loaded.migrated);
    assert_eq!(loaded.source_version, 0);
    assert_eq!(loaded.value.schema_version(), CURRENT_SCHEMA_VERSION);
    let bm = loaded
        .value
        .get(&ServerId::parse("srv-a").expect("id"))
        .expect("present");
    assert_eq!(bm.port, DEFAULT_MUMBLE_PORT);
    assert_eq!(bm.label, "");
    assert_eq!(bm.username, "");
    assert_eq!(bm.password, None);
    assert!(bm.access_tokens.is_empty());
    assert_eq!(bm.identity_id, None);
    assert!(!bm.auto_connect);
    assert_eq!(bm.last_channel, None);

    let explicit_zero = "schema_version = 0\n[[bookmarks]]\nid = \"srv-z\"\nhost = \"a.test\"\n";
    let z = BookmarksStore::from_toml_str(explicit_zero, Path::new("bookmarks.toml"))
        .expect("explicit 0 migrates");
    assert!(z.migrated);
    assert_eq!(z.source_version, 0);

    assert!(serde_json::from_str::<BookmarksFile>(r#"{"schema_version":null}"#).is_err());
    assert!(serde_json::from_str::<BookmarksFile>(r#"{"schema_version":2}"#).is_err());

    for bad_parse in [
        "schema_version = 1\n[[bookmarks]]\nhost = \"no-id.test\"\n",
        "schema_version = 1\n[[bookmarks]]\nid = \"no-host\"\n",
        "schema_version = 1\n[[bookmarks]]\nid = \"../evil\"\nhost = \"a.test\"\n",
        "schema_version = 1\n[[bookmarks]]\nid = \"ok\"\nhost = \"a.test\"\nidentity_id = \"../evil\"\n",
    ] {
        let err = BookmarksStore::from_toml_str(bad_parse, Path::new("bookmarks.toml"))
            .expect_err(&format!("expected parse error for {bad_parse:?}"));
        assert!(matches!(err, EmumbleError::ConfigParse { .. }));
    }

    for bad_domain in [
        "schema_version = 1\n[[bookmarks]]\nid = \"ok\"\nhost = \"a.test\"\nport = 0\n",
        "schema_version = 1\n[[bookmarks]]\nid = \"ok\"\nhost = \"   \"\n",
        "schema_version = 1\n[[bookmarks]]\nid = \"dup\"\nhost = \"a.test\"\n[[bookmarks]]\nid = \"dup\"\nhost = \"b.test\"\n",
    ] {
        let err = BookmarksStore::from_toml_str(bad_domain, Path::new("bookmarks.toml"))
            .expect_err(&format!("expected validation error for {bad_domain:?}"));
        assert!(matches!(
            err,
            EmumbleError::ConfigParse { .. } | EmumbleError::Validation(_)
        ));
    }
}

#[test]
fn debug_redacts_password_and_access_tokens() {
    let mut bm = make_bookmark("srv-sec", "Secret Server", "secret.example.com");
    bm.password = Some("top-secret-pass".to_owned());
    bm.access_tokens = vec!["alpha-tok".to_owned(), "beta-tok".to_owned()];

    let mut store = BookmarksStore::new();
    store.add(bm.clone()).expect("add secret bookmark");

    for rendered in [
        format!("{bm:?}"),
        format!("{:?}", store.as_file()),
        format!("{store:?}"),
    ] {
        assert!(!rendered.contains("top-secret-pass"), "rendered={rendered}");
        assert!(!rendered.contains("alpha-tok"), "rendered={rendered}");
        assert!(!rendered.contains("beta-tok"), "rendered={rendered}");
        assert!(
            rendered.contains("Some(\"[REDACTED]\")"),
            "rendered={rendered}"
        );
        assert!(
            rendered.contains("[REDACTED; count=2]"),
            "rendered={rendered}"
        );
        assert!(rendered.contains("Secret Server"), "rendered={rendered}");
        assert!(
            rendered.contains("secret.example.com"),
            "rendered={rendered}"
        );
    }

    let mut empty_pw = make_bookmark("srv-empty", "Empty", "empty.example.com");
    empty_pw.password = Some(String::new());
    let empty_pw_fmt = format!("{empty_pw:?}");
    assert!(empty_pw_fmt.contains("Some(\"[REDACTED]\")"));
    assert!(empty_pw_fmt.contains("access_tokens: []"));

    let no_pw = make_bookmark("srv-none", "None", "none.example.com");
    let no_pw_fmt = format!("{no_pw:?}");
    assert!(no_pw_fmt.contains("password: None"));
    assert!(!no_pw_fmt.contains("[REDACTED]"));
}

#[test]
fn saved_credentials_roundtrip_alias_validation_and_redaction() {
    let mut store = BookmarksStore::new();
    let mut bm = make_bookmark("srv-multi", "Guild", "voice.example.org");
    bm.username = "alice".to_owned();
    bm.password = Some("alice-secret".to_owned());
    bm.saved_credentials = vec![
        ServerCredential::new("bob", Some("bob-secret".to_owned())),
        ServerCredential::new("carol", None),
    ];
    store
        .add(bm.clone())
        .expect("add multi-credential bookmark");

    let toml_text = store
        .to_toml_string(Path::new("bookmarks.toml"))
        .expect("serialize toml");
    assert!(toml_text.contains("saved_credentials"), "toml={toml_text}");
    let loaded = BookmarksStore::from_toml_str(&toml_text, Path::new("bookmarks.toml"))
        .expect("reload toml");
    assert_eq!(loaded.value, store);

    let json = serde_json::to_string(store.as_file()).expect("serialize json");
    let loaded_json: BookmarksFile = serde_json::from_str(&json).expect("reload json");
    assert_eq!(loaded_json, *store.as_file());

    let alias_toml = "schema_version = 1\n[[bookmarks]]\nid = \"srv-alias\"\nhost = \"a.test\"\nusername = \"alice\"\n[[bookmarks.credentials]]\nusername = \"bob\"\npassword = \"pw\"\n";
    let aliased = BookmarksStore::from_toml_str(alias_toml, Path::new("bookmarks.toml"))
        .expect("credentials alias loads");
    let alias_bm = aliased.value.list().first().expect("bookmark");
    assert_eq!(alias_bm.saved_credentials.len(), 1);
    assert_eq!(alias_bm.saved_credentials[0].username, "bob");
    assert_eq!(
        alias_bm.saved_credentials[0].password.as_deref(),
        Some("pw")
    );

    let debug = format!("{bm:?}");
    assert!(!debug.contains("alice-secret"), "debug={debug}");
    assert!(!debug.contains("bob-secret"), "debug={debug}");
    assert!(debug.contains("REDACTED"), "debug={debug}");

    let mut invalid = bm.clone();
    invalid.saved_credentials[0].username = "bad\nname".to_owned();
    assert!(matches!(
        invalid.validate(),
        Err(EmumbleError::Validation(_))
    ));
}

#[test]
fn add_update_remove_reorder_and_move_invariants() {
    let mut store = BookmarksStore::new();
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
    assert_eq!(store.list()[1].id, id2);

    assert!(matches!(
        store.add(make_bookmark("s2", "Dup", "dup.test")),
        Err(EmumbleError::Validation(_))
    ));
    assert!(matches!(
        store.add(make_bookmark("s4", "Bad", "bad host")),
        Err(EmumbleError::Validation(_))
    ));
    assert_eq!(store.len(), 3);

    let mut updated = make_bookmark("s2", "Two Updated", "two2.test");
    updated.port = 12345;
    store.update(updated.clone()).expect("update s2");
    assert_eq!(store.list()[1], updated);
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

    store
        .reorder_by_ids(&[id3.clone(), id1.clone(), id2.clone()])
        .expect("reorder");
    assert_eq!(ids(&store), vec![id3.clone(), id1.clone(), id2.clone()]);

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
