use std::path::Path;

use super::super::{BookmarksFile, BookmarksStore, DEFAULT_MUMBLE_PORT, ServerBookmark};
use super::make_bookmark;
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::error::EmumbleError;
use crate::ids::{IdentityId, ServerId};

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

    store.add(full.clone()).expect("add full");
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

    // Option::None fields are omitted from both TOML and JSON.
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
        assert!(matches!(err, EmumbleError::Validation(_)));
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
