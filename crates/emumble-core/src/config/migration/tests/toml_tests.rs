use std::path::Path;

use super::super::{
    LoadedVersioned, SCHEMA_VERSION_KEY, load_json_versioned, load_toml_versioned,
    noop_toml_migration, parse_toml_versioned,
};
use super::SampleConfig;
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::error::EmumbleError;

#[test]
fn missing_file_returns_default_without_migration() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let missing_toml = tmp.path().join("missing.toml");
    let loaded_toml: LoadedVersioned<SampleConfig> =
        load_toml_versioned(&missing_toml, |_| panic!("hook must not run")).expect("missing toml");
    assert!(!loaded_toml.existed);
    assert!(!loaded_toml.migrated);
    assert_eq!(loaded_toml.source_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(loaded_toml.value, SampleConfig::default());

    let missing_json = tmp.path().join("missing.json");
    let loaded_json: LoadedVersioned<SampleConfig> =
        load_json_versioned(&missing_json, |_| panic!("hook must not run")).expect("missing json");
    assert!(!loaded_json.existed);
    assert!(!loaded_json.migrated);
    assert_eq!(loaded_json.source_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(loaded_json.value, SampleConfig::default());
}

#[test]
fn empty_missing_and_zero_toml_migrate_and_stamp_version_after_hook() {
    let path = Path::new("sample.toml");

    let empty: LoadedVersioned<SampleConfig> =
        parse_toml_versioned("", path, noop_toml_migration).expect("empty toml");
    assert!(empty.existed);
    assert!(empty.migrated);
    assert_eq!(empty.source_version, 0);
    assert_eq!(empty.value.schema_version, CURRENT_SCHEMA_VERSION);

    let missing_ver = "legacy_name = \"alice\"\n";
    let mut hook_called = false;
    let migrated: LoadedVersioned<SampleConfig> =
        parse_toml_versioned(missing_ver, path, |table| {
            hook_called = true;
            if let Some(val) = table.remove("legacy_name") {
                table.insert("name".to_owned(), val);
            }
            // Deliberately write 0 to confirm stamping happens *after* the hook.
            table.insert(SCHEMA_VERSION_KEY.to_owned(), toml::Value::Integer(0));
            Ok(())
        })
        .expect("missing schema_version migrates");
    assert!(hook_called);
    assert!(migrated.migrated);
    assert_eq!(migrated.source_version, 0);
    assert_eq!(migrated.value.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(migrated.value.name, "alice");

    let explicit_zero = "schema_version = 0\nname = \"bob\"\n";
    let mut zero_called = false;
    let zero_loaded: LoadedVersioned<SampleConfig> =
        parse_toml_versioned(explicit_zero, path, |_| {
            zero_called = true;
            Ok(())
        })
        .expect("explicit 0 migrates");
    assert!(zero_called);
    assert!(zero_loaded.migrated);
    assert_eq!(zero_loaded.source_version, 0);
    assert_eq!(zero_loaded.value.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(zero_loaded.value.name, "bob");
}

#[test]
fn current_version_skips_hook_and_ignores_unknown_fields() {
    let raw = "schema_version = 1\nname = \"ok\"\nfuture_key = 42\n[future_table]\nx = true\n";
    let loaded: LoadedVersioned<SampleConfig> =
        parse_toml_versioned(raw, Path::new("sample.toml"), |_| {
            panic!("v0->v1 hook must not run for v1")
        })
        .expect("v1 toml");
    assert!(loaded.existed);
    assert!(!loaded.migrated);
    assert_eq!(loaded.source_version, 1);
    assert_eq!(loaded.value.name, "ok");
}

#[test]
fn future_versions_and_invalid_version_types_fail_cleanly() {
    let path = Path::new("sample.toml");
    for future in [2_u32, u32::MAX] {
        let raw = format!("schema_version = {future}\n");
        let err = parse_toml_versioned::<SampleConfig, _>(&raw, path, noop_toml_migration)
            .expect_err("future version must fail");
        assert!(matches!(
            err,
            EmumbleError::UnsupportedSchemaVersion {
                found,
                max_supported: CURRENT_SCHEMA_VERSION,
            } if found == future
        ));
    }

    let invalid_versions = [
        "schema_version = -1\n",
        "schema_version = -9223372036854775808\n",
        "schema_version = 1.5\n",
        "schema_version = 1.0\n",
        "schema_version = 0.0\n",
        "schema_version = \"1\"\n",
        "schema_version = true\n",
        "schema_version = false\n",
        "schema_version = [1]\n",
        "schema_version = { v = 1 }\n",
        "schema_version = 2026-01-01\n",
        "schema_version = 4294967296\n",
        "schema_version = 9223372036854775807\n",
        "schema_version = 99999999999999999999\n",
    ];

    for raw in invalid_versions {
        let err = parse_toml_versioned::<SampleConfig, _>(raw, path, noop_toml_migration)
            .expect_err(&format!("expected invalid version {raw:?} to fail"));
        assert!(
            matches!(err, EmumbleError::ConfigParse { .. }),
            "raw={raw:?}, err={err:?}"
        );
    }
}

#[test]
fn corrupt_toml_preserves_file_and_does_not_echo_secret_lines() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let path = tmp.path().join("corrupt.toml");
    let secret = "SUPER_SECRET_PASSWORD_12345";
    let raw = format!("schema_version = 1\npassword = \"{secret}\"\n[[broken\n");
    std::fs::write(&path, &raw).expect("write corrupt file");

    let err = load_toml_versioned::<SampleConfig, _>(&path, noop_toml_migration)
        .expect_err("corrupt TOML must fail");
    match err {
        EmumbleError::ConfigParse {
            path: err_path,
            message,
        } => {
            assert_eq!(err_path, path);
            assert!(
                !message.contains(secret),
                "error message leaked secret TOML line: {message}"
            );
        }
        other => panic!("unexpected error variant: {other:?}"),
    }

    // File must remain byte-for-byte untouched.
    assert_eq!(std::fs::read_to_string(&path).expect("re-read"), raw);
}
