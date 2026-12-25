use std::path::Path;

use super::super::{
    LoadedVersioned, load_toml_versioned, noop_json_migration, noop_toml_migration,
    parse_json_versioned, serialize_toml_pretty,
};
use super::{SampleConfig, SampleItem};
use crate::config::CURRENT_SCHEMA_VERSION;
use crate::error::EmumbleError;

#[test]
fn json_versioning_and_error_cases() {
    let path = Path::new("sample.json");

    let missing_ver: LoadedVersioned<SampleConfig> =
        parse_json_versioned(r#"{"old":"alice"}"#, path, |obj| {
            if let Some(v) = obj.remove("old") {
                obj.insert("name".to_owned(), v);
            }
            Ok(())
        })
        .expect("missing json version");
    assert!(missing_ver.migrated);
    assert_eq!(missing_ver.source_version, 0);
    assert_eq!(missing_ver.value.name, "alice");
    assert_eq!(missing_ver.value.schema_version, CURRENT_SCHEMA_VERSION);

    let zero_ver: LoadedVersioned<SampleConfig> =
        parse_json_versioned(r#"{"schema_version":0}"#, path, noop_json_migration)
            .expect("zero json version");
    assert!(zero_ver.migrated);
    assert_eq!(zero_ver.source_version, 0);

    let v1: LoadedVersioned<SampleConfig> = parse_json_versioned(
        r#"{"schema_version":1,"name":"bob","extra":true}"#,
        path,
        |_| panic!("hook must not run for JSON v1"),
    )
    .expect("v1 json");
    assert!(!v1.migrated);
    assert_eq!(v1.source_version, 1);
    assert_eq!(v1.value.name, "bob");

    for future in [2_u32, u32::MAX] {
        let raw = format!(r#"{{"schema_version":{future}}}"#);
        let err = parse_json_versioned::<SampleConfig, _>(&raw, path, noop_json_migration)
            .expect_err("future json version");
        assert!(matches!(
            err,
            EmumbleError::UnsupportedSchemaVersion { found, max_supported: 1 } if found == future
        ));
    }

    for invalid in [
        r#"{"schema_version":-1}"#,
        r#"{"schema_version":1.5}"#,
        r#"{"schema_version":1.0}"#,
        r#"{"schema_version":"1"}"#,
        r#"{"schema_version":true}"#,
        r#"{"schema_version":null}"#,
        r#"{"schema_version":4294967296}"#,
        r#"[]"#,
        r#""str""#,
        r#"42"#,
        r#"true"#,
        r#"null"#,
        r#"{broken"#,
    ] {
        let err = parse_json_versioned::<SampleConfig, _>(invalid, path, noop_json_migration)
            .expect_err(&format!("expected invalid JSON {invalid} to fail"));
        assert!(
            matches!(err, EmumbleError::ConfigParse { .. }),
            "invalid={invalid}, err={err:?}"
        );
    }
}

#[test]
fn serialize_toml_pretty_orders_schema_version_and_maps_errors() {
    let cfg = SampleConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        name: "demo".to_owned(),
        items: vec![SampleItem {
            id: "one".to_owned(),
        }],
    };
    let rendered = serialize_toml_pretty(&cfg, Path::new("sample.toml")).expect("serialize");
    let ver_idx = rendered.find("schema_version = 1").expect("schema_version");
    let item_idx = rendered.find("[[items]]").expect("items table");
    assert!(ver_idx < item_idx, "rendered=\n{rendered}");

    // toml::to_string_pretty (0.8.23) buffers scalar fields before tables, while
    // non-table roots and non-string map keys still fail serialization cleanly.
    let scalar_err = serialize_toml_pretty(&42_u32, Path::new("bad.toml"))
        .expect_err("non-table TOML root must fail");
    assert!(matches!(scalar_err, EmumbleError::Validation(_)));

    let mut non_string_map = std::collections::BTreeMap::new();
    non_string_map.insert(1_u32, "one");
    let map_err = serialize_toml_pretty(&non_string_map, Path::new("bad_map.toml"))
        .expect_err("non-string TOML map key must fail");
    assert!(matches!(map_err, EmumbleError::Validation(_)));
}

#[test]
fn non_utf8_file_returns_storage_io_without_modifying_file() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let path = tmp.path().join("bad-utf8.toml");
    let raw = [0xff_u8, 0xfe, 0x00];
    std::fs::write(&path, raw).expect("write non-utf8");

    let err = load_toml_versioned::<SampleConfig, _>(&path, noop_toml_migration)
        .expect_err("non-utf8 must fail");
    assert!(matches!(err, EmumbleError::StorageIo { .. }));
    assert_eq!(std::fs::read(&path).expect("re-read"), raw);
}
