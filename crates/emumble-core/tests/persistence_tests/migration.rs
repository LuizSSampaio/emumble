use std::fs;

use emumble_core::config::{
    DEFAULT_MUMBLE_PORT, DEFAULT_VDO_SIGNALING_URL, TransmissionMode, UiTheme, compute_fingerprints,
};
use emumble_core::{CURRENT_SCHEMA_VERSION, ConfigStore, EmumbleError, UserOverrideKey};

use crate::helpers::{SHA256_A, colon_upper, temp_host_paths};

#[test]
fn f11_v0_migration_future_version_and_corrupt_file_preservation() {
    let (_dir, paths) = temp_host_paths();
    fs::create_dir_all(&paths.config_dir).expect("mkdir config");
    fs::create_dir_all(&paths.data_dir).expect("mkdir data");

    // Seed v0 files (missing schema_version) with unknown future fields.
    let v0_config = "[audio]\ntransmission_mode = \"vad\"\nunknown_future = 123\n[vdo]\ninclude_system_audio = true\n[ui]\ntheme = \"light\"\n";
    let v0_bookmarks =
        "[[bookmarks]]\nid = \"srv-v0\"\nhost = \"legacy.example.org\"\nfuture = true\n";
    let v0_tofu = format!(
        "[entries.\"legacy.example.org:64738\"]\nsha256_hex = \"{}\"\n",
        colon_upper(SHA256_A)
    );
    let (sha1, sha256) = compute_fingerprints(b"legacy-cert");
    let v0_identities = format!(
        "[[identities]]\nid = \"legacy-id\"\nlabel = \"Legacy\"\nsha1_hex = \"{sha1}\"\nsha256_hex = \"{sha256}\"\nformat = \"pem\"\nrelative_path = \"legacy-id.pem\"\ncreated_at_unix = 10\n"
    );
    let v0_overrides = "[entries.\"srv-v0:name:Alice\"]\nvolume = 1.25\nmuted = true\n";

    fs::write(paths.config_file(), v0_config).expect("write v0 config");
    fs::write(paths.bookmarks_file(), v0_bookmarks).expect("write v0 bookmarks");
    fs::write(paths.trusted_certs_file(), &v0_tofu).expect("write v0 tofu");
    fs::write(paths.identities_file(), &v0_identities).expect("write v0 identities");
    fs::write(paths.user_overrides_file(), v0_overrides).expect("write v0 overrides");

    // ConfigStore::open migrates in memory read-only without rewriting files on disk.
    let store = ConfigStore::open(paths.clone()).expect("open v0 store");
    assert_eq!(store.app_config().schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        store.audio_settings().transmission_mode,
        TransmissionMode::Vad
    );
    assert_eq!(
        store.vdo_settings().signaling_url,
        DEFAULT_VDO_SIGNALING_URL
    );
    assert!(store.vdo_settings().include_system_audio);
    assert_eq!(store.ui_settings().theme, UiTheme::Light);
    assert_eq!(store.bookmarks().len(), 1);
    assert_eq!(store.bookmarks()[0].port, DEFAULT_MUMBLE_PORT);
    assert_eq!(store.trusted_certs().len(), 1);
    assert_eq!(store.identities().len(), 1);
    assert_eq!(
        store
            .effective_user_override(&"srv-v0:name:Alice".parse::<UserOverrideKey>().expect("key")),
        (1.25, true)
    );
    assert_eq!(
        fs::read_to_string(paths.config_file()).expect("raw config"),
        v0_config
    );

    // Explicitly saving persists schema_version = 1.
    store.save_all().expect("save migrated store");
    for file in [
        paths.config_file(),
        paths.bookmarks_file(),
        paths.trusted_certs_file(),
        paths.identities_file(),
        paths.user_overrides_file(),
    ] {
        let text = fs::read_to_string(&file).expect("read saved");
        assert!(
            text.contains("schema_version = 1"),
            "missing schema_version = 1 in {}:\n{text}",
            file.display()
        );
    }

    // Future schema version returns explicit UnsupportedSchemaVersion without modifying disk.
    let future_toml = "schema_version = 2\n";
    fs::write(paths.config_file(), future_toml).expect("write future");
    let err = ConfigStore::open(paths.clone()).expect_err("future version must fail");
    assert!(matches!(
        err,
        EmumbleError::UnsupportedSchemaVersion {
            found: 2,
            max_supported: CURRENT_SCHEMA_VERSION
        }
    ));
    assert_eq!(
        fs::read_to_string(paths.config_file()).expect("re-read future"),
        future_toml
    );

    // Corrupt file returns ConfigParse without overwriting file or leaking secret values.
    let corrupt_payload = "schema_version = 1\npassword = \"TOP_SECRET_LINE\"\n[[broken\n";
    fs::write(paths.config_file(), corrupt_payload).expect("write corrupt");
    let err = ConfigStore::open(paths.clone()).expect_err("corrupt file must fail");
    match err {
        EmumbleError::ConfigParse { message, .. } => {
            assert!(
                !message.contains("TOP_SECRET_LINE"),
                "leaked secret: {message}"
            );
        }
        other => panic!("expected ConfigParse, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(paths.config_file()).expect("re-read corrupt"),
        corrupt_payload
    );
}
