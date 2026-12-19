use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::config::CURRENT_SCHEMA_VERSION;
use crate::error::{EmumbleError, Result};
use crate::storage;

/// Key storing the schema version integer in persisted configuration files.
pub const SCHEMA_VERSION_KEY: &str = "schema_version";

/// Deserializes an optional `schema_version` field while rejecting explicit `null`.
///
/// Pair with `#[serde(default)]` so absent keys decode as `None` (v0) while
/// present non-`u32` values (including `null`) fail deserialization.
pub(crate) fn deserialize_non_null_schema_version<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    u32::deserialize(deserializer).map(Some)
}

/// Result of parsing or loading a versioned configuration document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedVersioned<T> {
    pub value: T,
    pub source_version: u32,
    pub migrated: bool,
    pub existed: bool,
}

/// Default no-op `v0 -> v1` migration hook for TOML documents.
pub fn noop_toml_migration(_table: &mut toml::Table) -> Result<()> {
    Ok(())
}

/// Default no-op `v0 -> v1` migration hook for JSON documents.
pub fn noop_json_migration(_obj: &mut serde_json::Map<String, serde_json::Value>) -> Result<()> {
    Ok(())
}

/// Parses a versioned TOML configuration string without touching the filesystem.
///
/// Missing or explicit `0` `schema_version` runs `migrate_v0_to_v1` first and then
/// stamps `schema_version = CURRENT_SCHEMA_VERSION`. Future versions return
/// [`EmumbleError::UnsupportedSchemaVersion`].
pub fn parse_toml_versioned<T, F>(
    raw: &str,
    path: &Path,
    migrate_v0_to_v1: F,
) -> Result<LoadedVersioned<T>>
where
    T: DeserializeOwned,
    F: FnOnce(&mut toml::Table) -> Result<()>,
{
    let parsed: toml::Value = toml::from_str(raw)
        .map_err(|err| EmumbleError::config_parse(path, format_toml_error(&err)))?;

    let toml::Value::Table(mut table) = parsed else {
        return Err(EmumbleError::config_parse(
            path,
            format!("expected TOML root table, found {}", parsed.type_str()),
        ));
    };

    let source_version = match table.get(SCHEMA_VERSION_KEY) {
        None => 0,
        Some(toml::Value::Integer(n)) => u32::try_from(*n).map_err(|_| {
            EmumbleError::config_parse(
                path,
                format!("invalid '{SCHEMA_VERSION_KEY}' integer out of u32 range"),
            )
        })?,
        Some(other) => {
            return Err(EmumbleError::config_parse(
                path,
                format!(
                    "'{SCHEMA_VERSION_KEY}' must be a non-negative integer, found {}",
                    other.type_str()
                ),
            ));
        }
    };

    if source_version > CURRENT_SCHEMA_VERSION {
        return Err(EmumbleError::UnsupportedSchemaVersion {
            found: source_version,
            max_supported: CURRENT_SCHEMA_VERSION,
        });
    }

    let migrated = source_version < CURRENT_SCHEMA_VERSION;
    if migrated {
        migrate_v0_to_v1(&mut table)?;
        table.insert(
            SCHEMA_VERSION_KEY.to_owned(),
            toml::Value::Integer(i64::from(CURRENT_SCHEMA_VERSION)),
        );
        tracing::info!(
            path = %path.display(),
            from = source_version,
            to = CURRENT_SCHEMA_VERSION,
            "migrating configuration schema"
        );
    }

    let value: T = toml::Value::Table(table)
        .try_into()
        .map_err(|err: toml::de::Error| {
            EmumbleError::config_parse(path, format_toml_error(&err))
        })?;

    Ok(LoadedVersioned {
        value,
        source_version,
        migrated,
        existed: true,
    })
}

/// Loads and migrates a versioned TOML configuration file read-only.
///
/// Missing files return `T::default()` with `existed = false`. Corrupt or
/// unsupported files are never overwritten or modified.
pub fn load_toml_versioned<T, F>(path: &Path, migrate_v0_to_v1: F) -> Result<LoadedVersioned<T>>
where
    T: Default + DeserializeOwned,
    F: FnOnce(&mut toml::Table) -> Result<()>,
{
    match storage::read_optional_string(path)? {
        None => Ok(LoadedVersioned {
            value: T::default(),
            source_version: CURRENT_SCHEMA_VERSION,
            migrated: false,
            existed: false,
        }),
        Some(raw) => parse_toml_versioned(&raw, path, migrate_v0_to_v1),
    }
}

/// Parses a versioned JSON configuration string without touching the filesystem.
///
/// Missing or explicit `0` `schema_version` runs `migrate_v0_to_v1` first and then
/// stamps `schema_version = CURRENT_SCHEMA_VERSION`. Explicit `null`, negative
/// numbers, floats, strings, booleans, arrays, or objects return
/// [`EmumbleError::ConfigParse`].
pub fn parse_json_versioned<T, F>(
    raw: &str,
    path: &Path,
    migrate_v0_to_v1: F,
) -> Result<LoadedVersioned<T>>
where
    T: DeserializeOwned,
    F: FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> Result<()>,
{
    let parsed: serde_json::Value = serde_json::from_str(raw)
        .map_err(|err| EmumbleError::config_parse(path, err.to_string()))?;

    let serde_json::Value::Object(mut obj) = parsed else {
        return Err(EmumbleError::config_parse(
            path,
            format!(
                "expected JSON root object, found {}",
                json_type_name(&parsed)
            ),
        ));
    };

    let source_version = match obj.get(SCHEMA_VERSION_KEY) {
        None => 0,
        Some(serde_json::Value::Number(n)) => {
            let v_u64 = n.as_u64().ok_or_else(|| {
                EmumbleError::config_parse(
                    path,
                    format!("'{SCHEMA_VERSION_KEY}' must be a non-negative integer, found number"),
                )
            })?;
            u32::try_from(v_u64).map_err(|_| {
                EmumbleError::config_parse(
                    path,
                    format!("invalid '{SCHEMA_VERSION_KEY}' integer out of u32 range"),
                )
            })?
        }
        Some(other) => {
            return Err(EmumbleError::config_parse(
                path,
                format!(
                    "'{SCHEMA_VERSION_KEY}' must be a non-negative integer, found {}",
                    json_type_name(other)
                ),
            ));
        }
    };

    if source_version > CURRENT_SCHEMA_VERSION {
        return Err(EmumbleError::UnsupportedSchemaVersion {
            found: source_version,
            max_supported: CURRENT_SCHEMA_VERSION,
        });
    }

    let migrated = source_version < CURRENT_SCHEMA_VERSION;
    if migrated {
        migrate_v0_to_v1(&mut obj)?;
        obj.insert(
            SCHEMA_VERSION_KEY.to_owned(),
            serde_json::json!(CURRENT_SCHEMA_VERSION),
        );
        tracing::info!(
            path = %path.display(),
            from = source_version,
            to = CURRENT_SCHEMA_VERSION,
            "migrating configuration schema"
        );
    }

    let value: T = serde_json::from_value(serde_json::Value::Object(obj))
        .map_err(|err| EmumbleError::config_parse(path, err.to_string()))?;

    Ok(LoadedVersioned {
        value,
        source_version,
        migrated,
        existed: true,
    })
}

/// Loads and migrates a versioned JSON configuration file read-only.
///
/// Missing files return `T::default()` with `existed = false`. Corrupt or
/// unsupported files are never overwritten or modified.
pub fn load_json_versioned<T, F>(path: &Path, migrate_v0_to_v1: F) -> Result<LoadedVersioned<T>>
where
    T: Default + DeserializeOwned,
    F: FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> Result<()>,
{
    match storage::read_optional_string(path)? {
        None => Ok(LoadedVersioned {
            value: T::default(),
            source_version: CURRENT_SCHEMA_VERSION,
            migrated: false,
            existed: false,
        }),
        Some(raw) => parse_json_versioned(&raw, path, migrate_v0_to_v1),
    }
}

/// Serializes a typed configuration struct as pretty-printed TOML.
///
/// Callers must declare `schema_version` and other scalar fields before tables
/// and struct arrays to satisfy TOML serialization ordering rules.
pub fn serialize_toml_pretty<T: Serialize>(value: &T, path: &Path) -> Result<String> {
    toml::to_string_pretty(value).map_err(|err| {
        EmumbleError::validation(format!(
            "failed to serialize configuration for {}: {err}",
            path.display()
        ))
    })
}

fn format_toml_error(err: &toml::de::Error) -> String {
    // Use `err.message()` rather than `err.to_string()` so secret TOML source lines
    // (such as passwords or access tokens) are never echoed into errors or logs.
    match err.span() {
        Some(span) => format!("{} (at byte {}..{})", err.message(), span.start, span.end),
        None => err.message().to_owned(),
    }
}

fn json_type_name(val: &serde_json::Value) -> &'static str {
    match val {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    fn default_version() -> u32 {
        CURRENT_SCHEMA_VERSION
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    struct SampleConfig {
        #[serde(default = "default_version")]
        schema_version: u32,
        #[serde(default)]
        name: String,
        #[serde(default)]
        items: Vec<SampleItem>,
    }

    impl Default for SampleConfig {
        fn default() -> Self {
            Self {
                schema_version: CURRENT_SCHEMA_VERSION,
                name: String::new(),
                items: Vec::new(),
            }
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    struct SampleItem {
        id: String,
    }

    #[test]
    fn missing_file_returns_default_without_migration() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let missing_toml = tmp.path().join("missing.toml");
        let loaded_toml: LoadedVersioned<SampleConfig> =
            load_toml_versioned(&missing_toml, |_| panic!("hook must not run"))
                .expect("missing toml");
        assert!(!loaded_toml.existed);
        assert!(!loaded_toml.migrated);
        assert_eq!(loaded_toml.source_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(loaded_toml.value, SampleConfig::default());

        let missing_json = tmp.path().join("missing.json");
        let loaded_json: LoadedVersioned<SampleConfig> =
            load_json_versioned(&missing_json, |_| panic!("hook must not run"))
                .expect("missing json");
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
}
