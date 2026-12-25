use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use emumble_core::error::EmumbleError;
use emumble_core::ids::IdentityId;
use emumble_core::paths::{AppPaths, TargetPlatform};
use emumble_core::storage::{
    FileSensitivity, read_optional_bytes, read_optional_string, write_atomic,
};

// ---------------------------------------------------------------------------
// Isolated AppPaths & Env Injection Helpers (Rust 2024 safe: zero env mutation)
// ---------------------------------------------------------------------------

pub fn linux_paths_for_temp(root: &Path) -> Result<AppPaths, EmumbleError> {
    let mut vars: BTreeMap<&str, OsString> = BTreeMap::new();
    vars.insert("HOME", root.join("home").into_os_string());
    vars.insert("XDG_CONFIG_HOME", root.join("xdg_config").into_os_string());
    vars.insert("XDG_DATA_HOME", root.join("xdg_data").into_os_string());
    vars.insert("XDG_STATE_HOME", root.join("xdg_state").into_os_string());
    AppPaths::resolve_for(TargetPlatform::Linux, |k| vars.get(k).cloned())
}

pub fn windows_paths_from_map(vars: &BTreeMap<&str, OsString>) -> Result<AppPaths, EmumbleError> {
    AppPaths::resolve_for(TargetPlatform::Windows, |k| vars.get(k).cloned())
}

pub fn managed_identity_file_path(paths: &AppPaths, id: &IdentityId, ext: &str) -> PathBuf {
    paths.managed_identity_path(id, ext)
}

pub fn normalize_separators(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

// ---------------------------------------------------------------------------
// Disk Persistence & Legacy Config Helpers
// ---------------------------------------------------------------------------

/// Dynamically inspect a persisted `config_file()` (TOML or JSON) and write a
/// `schema_version = 0` legacy variant stripping optional newer fields so
/// migration tests remain format-agnostic (anti-brittleness rule #1).
pub fn downgrade_config_file_to_v0_missing_new_sections(config_path: &Path) {
    let raw = read_optional_string(config_path)
        .expect("read config file")
        .expect("config file must exist before downgrade");
    let is_json = config_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        || raw.trim_start().starts_with('{');

    let updated = if is_json {
        let mut doc: serde_json::Value =
            serde_json::from_str(&raw).expect("parse existing JSON config");
        if let Some(obj) = doc.as_object_mut() {
            obj.insert("schema_version".to_string(), serde_json::json!(0));
            obj.remove("vdo");
            obj.remove("ui");
            if let Some(audio) = obj.get_mut("audio").and_then(|v| v.as_object_mut()) {
                audio.remove("opus_bitrate_bps");
                audio.remove("opus_frame_ms");
            }
        }
        serde_json::to_string_pretty(&doc).expect("serialize v0 JSON config")
    } else {
        let mut doc: toml::Value = toml::from_str(&raw).expect("parse existing TOML config");
        if let Some(table) = doc.as_table_mut() {
            table.insert("schema_version".to_string(), toml::Value::Integer(0));
            table.remove("vdo");
            table.remove("ui");
            if let Some(audio) = table.get_mut("audio").and_then(toml::Value::as_table_mut) {
                audio.remove("opus_bitrate_bps");
                audio.remove("opus_frame_ms");
            }
        }
        toml::to_string_pretty(&doc).expect("serialize v0 TOML config")
    };

    write_atomic(config_path, updated.as_bytes(), FileSensitivity::Standard)
        .expect("write v0 config atomically");
}

pub fn count_stray_temp_files(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            s.contains(".tmp") || s.starts_with(".tmp")
        })
        .count()
}

pub fn read_raw_bytes(path: &Path) -> Result<Option<Vec<u8>>, EmumbleError> {
    read_optional_bytes(path)
}

pub fn write_raw_atomic(
    path: &Path,
    bytes: &[u8],
    sensitivity: FileSensitivity,
) -> Result<(), EmumbleError> {
    write_atomic(path, bytes, sensitivity)
}
