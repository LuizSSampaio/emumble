use std::fs;
use std::path::Path;

// ---------------------------------------------------------------------------
// Dynamic TOML / JSON On-Disk Document Manipulation (Format-Agnostic)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum DiskDoc {
    Json(serde_json::Value),
    Toml(toml::Table),
}

pub fn read_disk_doc(path: &Path) -> DiskDoc {
    let raw = fs::read_to_string(path)
        .unwrap_or_else(|err| panic!("failed reading {}: {err}", path.display()));
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase);
    let trimmed = raw.trim_start();

    if ext.as_deref() == Some("json") {
        let val: serde_json::Value = serde_json::from_str(&raw)
            .unwrap_or_else(|err| panic!("failed parsing JSON {}: {err}", path.display()));
        DiskDoc::Json(val)
    } else if ext.as_deref() == Some("toml") {
        let tbl: toml::Table = toml::from_str(&raw)
            .unwrap_or_else(|err| panic!("failed parsing TOML {}: {err}", path.display()));
        DiskDoc::Toml(tbl)
    } else if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let val: serde_json::Value = serde_json::from_str(&raw)
            .unwrap_or_else(|err| panic!("failed parsing JSON {}: {err}", path.display()));
        DiskDoc::Json(val)
    } else if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
        DiskDoc::Json(val)
    } else {
        let tbl: toml::Table = toml::from_str(&raw).unwrap_or_else(|err| {
            panic!("failed parsing {} as JSON or TOML: {err}", path.display())
        });
        DiskDoc::Toml(tbl)
    }
}

pub fn write_disk_doc(path: &Path, doc: &DiskDoc) {
    let serialized = match doc {
        DiskDoc::Json(val) => serde_json::to_string_pretty(val).expect("serialize JSON"),
        DiskDoc::Toml(tbl) => toml::to_string_pretty(tbl).expect("serialize TOML"),
    };
    fs::write(path, serialized.as_bytes())
        .unwrap_or_else(|err| panic!("failed writing {}: {err}", path.display()));
}

pub fn read_schema_version(path: &Path) -> u64 {
    match read_disk_doc(path) {
        DiskDoc::Json(serde_json::Value::Object(map)) => map
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or_else(|| panic!("missing integer schema_version in {}", path.display())),
        DiskDoc::Toml(tbl) => tbl
            .get("schema_version")
            .and_then(toml::Value::as_integer)
            .and_then(|v| u64::try_from(v).ok())
            .unwrap_or_else(|| panic!("missing integer schema_version in {}", path.display())),
        other => panic!(
            "expected root object/table in {}, got {other:?}",
            path.display()
        ),
    }
}

pub fn set_schema_version_u64(path: &Path, version: u64) {
    let mut doc = read_disk_doc(path);
    match &mut doc {
        DiskDoc::Json(serde_json::Value::Object(map)) => {
            assert!(
                map.contains_key("schema_version"),
                "schema_version missing in {}",
                path.display()
            );
            map.insert("schema_version".to_owned(), serde_json::json!(version));
        }
        DiskDoc::Toml(tbl) => {
            assert!(
                tbl.contains_key("schema_version"),
                "schema_version missing in {}",
                path.display()
            );
            let as_i64 = i64::try_from(version)
                .unwrap_or_else(|_| panic!("TOML cannot represent integer {version} (> i64::MAX)"));
            tbl.insert("schema_version".to_owned(), toml::Value::Integer(as_i64));
        }
        _ => panic!("expected root object/table in {}", path.display()),
    }
    write_disk_doc(path, &doc);
}

pub fn set_schema_version_u32_max(path: &Path) {
    set_schema_version_u64(path, u64::from(u32::MAX));
}

pub fn set_schema_version_str(path: &Path, raw: &str) {
    let mut doc = read_disk_doc(path);
    match &mut doc {
        DiskDoc::Json(serde_json::Value::Object(map)) => {
            map.insert(
                "schema_version".to_owned(),
                serde_json::Value::String(raw.to_owned()),
            );
        }
        DiskDoc::Toml(tbl) => {
            tbl.insert(
                "schema_version".to_owned(),
                toml::Value::String(raw.to_owned()),
            );
        }
        _ => panic!("expected root object/table in {}", path.display()),
    }
    write_disk_doc(path, &doc);
}

pub fn remove_schema_version(path: &Path) {
    let mut doc = read_disk_doc(path);
    match &mut doc {
        DiskDoc::Json(serde_json::Value::Object(map)) => {
            assert!(
                map.remove("schema_version").is_some(),
                "expected schema_version in {}",
                path.display()
            );
        }
        DiskDoc::Toml(tbl) => {
            assert!(
                tbl.remove("schema_version").is_some(),
                "expected schema_version in {}",
                path.display()
            );
        }
        _ => panic!("expected root object/table in {}", path.display()),
    }
    write_disk_doc(path, &doc);
}
