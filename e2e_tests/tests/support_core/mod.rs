#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use emumble_core::config::{
    AudioSettings, ClientIdentityMeta, IdentityFormat, IdentityImportRequest, IdentityMaterial,
    ServerBookmark, TofuLookup, TransmissionMode, TrustedServerCert, TurnServerConfig, UiDensity,
    UiSettings, UiTheme, UserLocalOverride, VdoEncoderPreference, VdoPreset, VdoSettings,
    managed_relative_path,
};
use emumble_core::{
    AppEvent, AppPaths, BackendCommand, ConfigStore, EmumbleError, IdentityId, Result,
    ServerEndpointKey, ServerId, TargetPlatform, TrustedServerCertSummary, UiWaker, UserKey,
    UserOverrideKey,
};
use tempfile::TempDir;

/// Thread-safe [`UiWaker`] counting wakeups for headless tests.
#[derive(Debug, Default)]
pub struct CountingWaker {
    count: Arc<AtomicUsize>,
}

impl CountingWaker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }
}

impl UiWaker for CountingWaker {
    fn wake(&self) {
        self.count.fetch_add(1, Ordering::SeqCst);
    }
}

/// Returns the repository root (`../` from `e2e_tests`).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("e2e_tests must live inside repository root")
        .to_path_buf()
}

/// Creates a fresh [`TempDir`] and resolves an isolated Linux [`AppPaths`] tree inside it
/// without mutating process-global environment variables.
pub fn temp_paths() -> (TempDir, AppPaths) {
    let dir = TempDir::new().expect("create temp dir");
    let cfg = dir.path().join("xdg_config");
    let data = dir.path().join("xdg_data");
    let state = dir.path().join("xdg_state");
    let home = dir.path().join("home");

    let paths = AppPaths::resolve_for(TargetPlatform::Linux, |key| match key {
        "XDG_CONFIG_HOME" => Some(cfg.as_os_str().to_os_string()),
        "XDG_DATA_HOME" => Some(data.as_os_str().to_os_string()),
        "XDG_STATE_HOME" => Some(state.as_os_str().to_os_string()),
        "HOME" => Some(home.as_os_str().to_os_string()),
        _ => None,
    })
    .expect("resolve isolated Linux AppPaths");

    (dir, paths)
}

/// Normalizes backslashes to forward slashes so Windows suffix assertions work on Linux hosts.
pub fn normalize_slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Asserts exact Unix permission bits (`0o777` mask) on Unix hosts.
#[cfg(unix)]
pub fn assert_unix_mode(path: &Path, expected_mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let meta = fs::metadata(path).unwrap_or_else(|err| {
        panic!("failed to stat {}: {err}", path.display());
    });
    let actual = meta.permissions().mode() & 0o777;
    assert_eq!(
        actual,
        expected_mode,
        "unexpected Unix permissions on {}: expected {expected_mode:#o}, got {actual:#o}",
        path.display()
    );
}

#[cfg(not(unix))]
pub fn assert_unix_mode(path: &Path, _expected_mode: u32) {
    assert!(path.exists(), "expected path {} to exist", path.display());
}

/// Lists non-`.` / `..` filenames inside `dir` sorted alphabetically.
pub fn list_dir_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("read_dir failed for {}: {err}", dir.display()))
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// Writes syntax invalid in both TOML and JSON to `path`.
pub fn write_corrupt_polyglot(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, b"<<<INVALID_SYNTAX>>> {{{").expect("write corrupt payload");
}

// ---------------------------------------------------------------------------
// Frozen M1 ID & Event Constructors
// ---------------------------------------------------------------------------

pub fn parse_server_id(raw: &str) -> Result<ServerId> {
    ServerId::parse(raw)
}

pub fn parse_identity_id(raw: &str) -> Result<IdentityId> {
    IdentityId::parse(raw)
}

pub fn user_key_cert_hash(hex: &str) -> Result<UserKey> {
    UserKey::cert_hash(hex)
}

pub fn user_key_name(name: &str) -> Result<UserKey> {
    UserKey::name(name)
}

pub fn user_override_key(server_id: ServerId, user: UserKey) -> UserOverrideKey {
    UserOverrideKey::new(server_id, user)
}

pub fn managed_identity_path(paths: &AppPaths, id: &IdentityId, ext: &str) -> Result<PathBuf> {
    Ok(paths.managed_identity_path(id, ext))
}

pub fn make_backend_connect(
    bookmark_id: Option<ServerId>,
    endpoint: ServerEndpointKey,
    username: &str,
    password: Option<&str>,
    identity_id: Option<IdentityId>,
) -> BackendCommand {
    BackendCommand::Connect {
        bookmark_id,
        endpoint,
        username: username.to_owned(),
        password: password.map(str::to_owned),
        identity_id,
    }
}

pub fn make_tofu_challenge(
    endpoint: ServerEndpointKey,
    sha256_hex: &str,
    previous_sha256: Option<&str>,
) -> AppEvent {
    AppEvent::TofuChallenge {
        endpoint,
        cert: TrustedServerCertSummary {
            sha256_hex: sha256_hex.to_owned(),
            sha1_hex: Some("a94a8fe5ccb19ba61c4c0873d391e987982fbbd3".to_owned()),
            subject: Some("CN=voice.example.org".to_owned()),
            issuer: Some("CN=voice.example.org".to_owned()),
            valid_from: Some("2026-01-01T00:00:00Z".to_owned()),
            valid_until: Some("2027-01-01T00:00:00Z".to_owned()),
        },
        previous_sha256: previous_sha256.map(str::to_owned),
    }
}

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

fn json_remove_keys_in_object(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> usize {
    let mut removed = 0;
    for k in keys {
        if obj.remove(*k).is_some() {
            removed += 1;
        }
    }
    for val in obj.values_mut() {
        match val {
            serde_json::Value::Object(child) => {
                removed += json_remove_keys_in_object(child, keys);
            }
            serde_json::Value::Array(arr) => {
                for elem in arr {
                    if let serde_json::Value::Object(child) = elem {
                        removed += json_remove_keys_in_object(child, keys);
                    }
                }
            }
            _ => {}
        }
    }
    removed
}

fn toml_remove_keys_in_table(tbl: &mut toml::Table, keys: &[&str]) -> usize {
    let mut removed = 0;
    for k in keys {
        if tbl.remove(*k).is_some() {
            removed += 1;
        }
    }
    for (_key, val) in tbl.iter_mut() {
        match val {
            toml::Value::Table(child) => {
                removed += toml_remove_keys_in_table(child, keys);
            }
            toml::Value::Array(arr) => {
                for elem in arr {
                    if let toml::Value::Table(child) = elem {
                        removed += toml_remove_keys_in_table(child, keys);
                    }
                }
            }
            _ => {}
        }
    }
    removed
}

/// Removes any matching keys anywhere in a TOML/JSON document and asserts at least one removal.
pub fn remove_doc_keys(path: &Path, candidate_keys: &[&str]) {
    let mut doc = read_disk_doc(path);
    let count = match &mut doc {
        DiskDoc::Json(serde_json::Value::Object(map)) => {
            json_remove_keys_in_object(map, candidate_keys)
        }
        DiskDoc::Toml(tbl) => toml_remove_keys_in_table(tbl, candidate_keys),
        _ => panic!("expected root object/table in {}", path.display()),
    };
    assert!(
        count > 0,
        "expected at least one of {:?} in {} to remove",
        candidate_keys,
        path.display()
    );
    write_disk_doc(path, &doc);
}

fn json_set_first_matching_key(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
    new_val: serde_json::Value,
) -> bool {
    for k in keys {
        if obj.contains_key(*k) {
            obj.insert((*k).to_owned(), new_val);
            return true;
        }
    }
    for val in obj.values_mut() {
        match val {
            serde_json::Value::Object(child) => {
                if json_set_first_matching_key(child, keys, new_val.clone()) {
                    return true;
                }
            }
            serde_json::Value::Array(arr) => {
                for elem in arr {
                    if let serde_json::Value::Object(child) = elem
                        && json_set_first_matching_key(child, keys, new_val.clone())
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn toml_set_first_matching_key(tbl: &mut toml::Table, keys: &[&str], new_val: toml::Value) -> bool {
    for k in keys {
        if tbl.contains_key(*k) {
            tbl.insert((*k).to_owned(), new_val);
            return true;
        }
    }
    for (_key, val) in tbl.iter_mut() {
        match val {
            toml::Value::Table(child) => {
                if toml_set_first_matching_key(child, keys, new_val.clone()) {
                    return true;
                }
            }
            toml::Value::Array(arr) => {
                for elem in arr {
                    if let toml::Value::Table(child) = elem
                        && toml_set_first_matching_key(child, keys, new_val.clone())
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

/// Replaces the first matching string field inside the persisted TOML/JSON document.
pub fn replace_doc_str_field(path: &Path, candidate_keys: &[&str], value: &str) {
    let mut doc = read_disk_doc(path);
    let updated = match &mut doc {
        DiskDoc::Json(serde_json::Value::Object(map)) => json_set_first_matching_key(
            map,
            candidate_keys,
            serde_json::Value::String(value.to_owned()),
        ),
        DiskDoc::Toml(tbl) => {
            toml_set_first_matching_key(tbl, candidate_keys, toml::Value::String(value.to_owned()))
        }
        _ => panic!("expected root object/table in {}", path.display()),
    };
    assert!(
        updated,
        "expected one of {:?} in {} to update string field",
        candidate_keys,
        path.display()
    );
    write_disk_doc(path, &doc);
}

/// Replaces the first matching integer field inside the persisted TOML/JSON document.
pub fn replace_doc_int_field(path: &Path, candidate_keys: &[&str], value: i64) {
    let mut doc = read_disk_doc(path);
    let updated = match &mut doc {
        DiskDoc::Json(serde_json::Value::Object(map)) => {
            json_set_first_matching_key(map, candidate_keys, serde_json::json!(value))
        }
        DiskDoc::Toml(tbl) => {
            toml_set_first_matching_key(tbl, candidate_keys, toml::Value::Integer(value))
        }
        _ => panic!("expected root object/table in {}", path.display()),
    };
    assert!(
        updated,
        "expected one of {:?} in {} to update integer field",
        candidate_keys,
        path.display()
    );
    write_disk_doc(path, &doc);
}

// ---------------------------------------------------------------------------
// ConfigStore Lifecycle & Save Helpers
// ---------------------------------------------------------------------------

pub fn open_store(paths: AppPaths) -> Result<ConfigStore> {
    ConfigStore::open(paths)
}

pub fn save_all(store: &ConfigStore) -> Result<()> {
    store.save_all()
}

pub fn save_config(store: &ConfigStore) -> Result<()> {
    store.save_config()
}

pub fn save_bookmarks(store: &ConfigStore) -> Result<()> {
    store.save_bookmarks()
}

pub fn save_trusted_certs(store: &ConfigStore) -> Result<()> {
    store.save_trusted_certs()
}

pub fn save_identities(store: &ConfigStore) -> Result<()> {
    store.save_identities()
}

pub fn save_user_overrides(store: &ConfigStore) -> Result<()> {
    store.save_user_overrides()
}

// ---------------------------------------------------------------------------
// Server Bookmarks Adapter (F12)
// ---------------------------------------------------------------------------

pub fn new_bookmark(label: &str, host: &str, username: &str) -> Result<ServerBookmark> {
    ServerBookmark::new(label, host, username)
}

fn current_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock after UNIX epoch")
        .as_secs() as i64
}

pub fn bookmark_with_fields(
    label: &str,
    host: &str,
    port: u16,
    username: &str,
    password: Option<&str>,
    access_tokens: &[&str],
    identity_id: Option<IdentityId>,
    auto_connect: bool,
    last_channel: Option<&[&str]>,
) -> Result<ServerBookmark> {
    let mut b = ServerBookmark::new(label, host, username)?;
    b.port = port;
    b.password = password.map(str::to_owned);
    b.access_tokens = access_tokens.iter().map(|s| (*s).to_owned()).collect();
    b.identity_id = identity_id;
    b.auto_connect = auto_connect;
    b.last_channel = last_channel.map(|segs| segs.iter().map(|s| (*s).to_owned()).collect());
    b.validate()?;
    Ok(b)
}

pub fn add_bookmark(store: &mut ConfigStore, bookmark: ServerBookmark) -> Result<ServerId> {
    let id = bookmark.id.clone();
    store.add_bookmark(bookmark)?;
    Ok(id)
}

pub fn list_bookmarks(store: &ConfigStore) -> &[ServerBookmark] {
    store.bookmarks()
}

pub fn get_bookmark<'a>(store: &'a ConfigStore, id: &ServerId) -> Option<&'a ServerBookmark> {
    store.bookmarks().iter().find(|b| &b.id == id)
}

pub fn update_bookmark(store: &mut ConfigStore, bookmark: ServerBookmark) -> Result<()> {
    store.update_bookmark(bookmark)
}

pub fn reorder_bookmarks(store: &mut ConfigStore, ordered_ids: &[ServerId]) -> Result<()> {
    store.reorder_bookmarks(ordered_ids)
}

pub fn remove_bookmark(store: &mut ConfigStore, id: &ServerId) -> Result<()> {
    store.remove_bookmark(id).map(|_| ())
}

// ---------------------------------------------------------------------------
// TOFU Trusted Server Certs Adapter (F13)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TofuOutcome {
    Unknown,
    Matched,
    Mismatch { expected_sha256: String },
}

#[derive(Debug, Clone)]
pub struct TofuCertInput<'a> {
    pub sha256_hex: &'a str,
    pub sha1_hex: Option<&'a str>,
    pub subject: Option<&'a str>,
    pub issuer: Option<&'a str>,
    pub valid_from: Option<&'a str>,
    pub valid_until: Option<&'a str>,
}

pub fn tofu_verify(
    store: &mut ConfigStore,
    endpoint: &ServerEndpointKey,
    presented_sha256: &str,
) -> Result<TofuOutcome> {
    match store.verify_trusted_cert(endpoint, presented_sha256)? {
        TofuLookup::Unknown => Ok(TofuOutcome::Unknown),
        TofuLookup::Matched(_) => Ok(TofuOutcome::Matched),
        TofuLookup::Mismatch { expected, .. } => Ok(TofuOutcome::Mismatch {
            expected_sha256: expected.sha256_hex,
        }),
    }
}

pub fn tofu_trust_first(
    store: &mut ConfigStore,
    endpoint: ServerEndpointKey,
    input: TofuCertInput<'_>,
) -> Result<()> {
    let cert = TrustedServerCert::new(
        input.sha256_hex,
        input.sha1_hex,
        input.subject.map(str::to_owned),
        input.issuer.map(str::to_owned),
        input.valid_from.map(str::to_owned),
        input.valid_until.map(str::to_owned),
        current_unix_secs(),
    )?;
    store.trust_server_cert(endpoint, cert)
}

pub fn tofu_replace_trusted(
    store: &mut ConfigStore,
    endpoint: ServerEndpointKey,
    input: TofuCertInput<'_>,
) -> Result<()> {
    let cert = TrustedServerCert::new(
        input.sha256_hex,
        input.sha1_hex,
        input.subject.map(str::to_owned),
        input.issuer.map(str::to_owned),
        input.valid_from.map(str::to_owned),
        input.valid_until.map(str::to_owned),
        current_unix_secs(),
    )?;
    store.replace_trusted_cert(endpoint, cert).map(|_| ())
}

pub fn tofu_get<'a>(
    store: &'a ConfigStore,
    endpoint: &ServerEndpointKey,
) -> Option<&'a TrustedServerCert> {
    store.trusted_cert(endpoint)
}

pub fn tofu_remove(store: &mut ConfigStore, endpoint: &ServerEndpointKey) -> Result<()> {
    store
        .remove_trusted_cert(endpoint)
        .map(|_| ())
        .ok_or_else(|| EmumbleError::not_found(format!("trusted cert '{endpoint}'")))
}

fn json_backdate_ts(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
    old_iso: &str,
    old_unix: i64,
) -> bool {
    for k in keys {
        if let Some(existing) = obj.get_mut(*k) {
            match existing {
                serde_json::Value::String(_) => {
                    *existing = serde_json::Value::String(old_iso.to_owned());
                    return true;
                }
                serde_json::Value::Number(_) => {
                    *existing = serde_json::json!(old_unix);
                    return true;
                }
                _ => {}
            }
        }
    }
    for val in obj.values_mut() {
        match val {
            serde_json::Value::Object(child) => {
                if json_backdate_ts(child, keys, old_iso, old_unix) {
                    return true;
                }
            }
            serde_json::Value::Array(arr) => {
                for elem in arr {
                    if let serde_json::Value::Object(child) = elem
                        && json_backdate_ts(child, keys, old_iso, old_unix)
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn toml_backdate_ts(tbl: &mut toml::Table, keys: &[&str], old_iso: &str, old_unix: i64) -> bool {
    for k in keys {
        if let Some(existing) = tbl.get_mut(*k) {
            match existing {
                toml::Value::String(_) => {
                    *existing = toml::Value::String(old_iso.to_owned());
                    return true;
                }
                toml::Value::Integer(_) => {
                    *existing = toml::Value::Integer(old_unix);
                    return true;
                }
                toml::Value::Datetime(dt) => {
                    if let Ok(parsed) = old_iso.parse::<toml::value::Datetime>() {
                        *dt = parsed;
                        return true;
                    }
                }
                _ => {}
            }
        }
    }
    for (_key, val) in tbl.iter_mut() {
        match val {
            toml::Value::Table(child) => {
                if toml_backdate_ts(child, keys, old_iso, old_unix) {
                    return true;
                }
            }
            toml::Value::Array(arr) => {
                for elem in arr {
                    if let toml::Value::Table(child) = elem
                        && toml_backdate_ts(child, keys, old_iso, old_unix)
                    {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

/// Seeds `first_seen_unix` and `last_seen_unix` on disk for a stored TOFU record to an older timestamp
/// so tests can verify `last_seen_unix` advances on match while `first_seen_unix` stays unchanged without sleeping.
pub fn backdate_tofu_timestamps_on_disk(path: &Path, old_iso: &str, old_unix: i64) {
    let mut doc = read_disk_doc(path);
    for keys in [
        &["first_seen_unix", "first_seen", "first_seen_at"][..],
        &["last_seen_unix", "last_seen", "last_seen_at"][..],
    ] {
        let updated = match &mut doc {
            DiskDoc::Json(serde_json::Value::Object(map)) => {
                json_backdate_ts(map, keys, old_iso, old_unix)
            }
            DiskDoc::Toml(tbl) => toml_backdate_ts(tbl, keys, old_iso, old_unix),
            _ => panic!("expected root object/table in {}", path.display()),
        };
        assert!(
            updated,
            "expected timestamp field {:?} in {}",
            keys,
            path.display()
        );
    }
    write_disk_doc(path, &doc);
}

// ---------------------------------------------------------------------------
// Client Identities Adapter (F14)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityKind {
    Pem,
    P12,
}

impl From<IdentityKind> for IdentityFormat {
    fn from(kind: IdentityKind) -> Self {
        match kind {
            IdentityKind::Pem => IdentityFormat::Pem,
            IdentityKind::P12 => IdentityFormat::Pkcs12,
        }
    }
}

pub fn store_managed_identity(
    store: &mut ConfigStore,
    id: IdentityId,
    label: &str,
    kind: IdentityKind,
    bytes: &[u8],
    passphrase: Option<&str>,
) -> Result<ClientIdentityMeta> {
    let material = IdentityMaterial::new(bytes.to_vec(), passphrase.map(str::to_owned))?;
    store.import_identity(IdentityImportRequest {
        id,
        label: label.to_owned(),
        common_name: None,
        format: kind.into(),
        material,
        created_at_unix: current_unix_secs(),
    })
}

pub fn register_identity_meta(
    store: &mut ConfigStore,
    id: IdentityId,
    label: &str,
    kind: IdentityKind,
    sha1_hex: &str,
    sha256_hex: &str,
) -> Result<()> {
    let format: IdentityFormat = kind.into();
    let relative_path = managed_relative_path(&id, format);
    store.register_identity(ClientIdentityMeta {
        id,
        label: label.to_owned(),
        common_name: None,
        sha1_hex: sha1_hex.to_owned(),
        sha256_hex: sha256_hex.to_owned(),
        format,
        relative_path,
        created_at_unix: current_unix_secs(),
        has_passphrase: false,
    })
}

pub fn list_identities(store: &ConfigStore) -> &[ClientIdentityMeta] {
    store.identities()
}

pub fn get_identity<'a>(store: &'a ConfigStore, id: &IdentityId) -> Option<&'a ClientIdentityMeta> {
    store.identities().iter().find(|meta| &meta.id == id)
}

pub fn read_identity_bytes(store: &ConfigStore, id: &IdentityId) -> Result<Vec<u8>> {
    store.read_identity_bytes(id)
}

pub fn update_identity_label(
    store: &mut ConfigStore,
    id: &IdentityId,
    new_label: &str,
) -> Result<()> {
    store.rename_identity(id, new_label)
}

pub fn delete_identity(store: &mut ConfigStore, id: &IdentityId) -> Result<()> {
    store.remove_identity(id).map(|_| ())
}

// ---------------------------------------------------------------------------
// Audio Settings Adapter (F15)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioTxMode {
    PushToTalk,
    Vad,
    Continuous,
}

impl From<AudioTxMode> for TransmissionMode {
    fn from(mode: AudioTxMode) -> Self {
        match mode {
            AudioTxMode::PushToTalk => TransmissionMode::PushToTalk,
            AudioTxMode::Vad => TransmissionMode::Vad,
            AudioTxMode::Continuous => TransmissionMode::Continuous,
        }
    }
}

impl From<TransmissionMode> for AudioTxMode {
    fn from(mode: TransmissionMode) -> Self {
        match mode {
            TransmissionMode::PushToTalk => AudioTxMode::PushToTalk,
            TransmissionMode::Vad => AudioTxMode::Vad,
            TransmissionMode::Continuous => AudioTxMode::Continuous,
        }
    }
}

pub fn audio_settings(store: &ConfigStore) -> &AudioSettings {
    store.audio_settings()
}

pub fn set_audio_settings(store: &mut ConfigStore, settings: AudioSettings) -> Result<()> {
    store.set_audio_settings(settings)
}

pub fn set_audio_tx_mode(settings: &mut AudioSettings, mode: AudioTxMode) {
    settings.transmission_mode = mode.into();
}

pub fn audio_tx_mode(settings: &AudioSettings) -> AudioTxMode {
    settings.transmission_mode.into()
}

// ---------------------------------------------------------------------------
// Per-User Local Overrides Adapter (F16)
// ---------------------------------------------------------------------------

pub fn get_user_override(store: &ConfigStore, key: &UserOverrideKey) -> (f32, bool) {
    store.effective_user_override(key)
}

pub fn get_user_override_entry<'a>(
    store: &'a ConfigStore,
    key: &UserOverrideKey,
) -> Option<&'a UserLocalOverride> {
    store.user_override(key)
}

pub fn set_user_override(
    store: &mut ConfigStore,
    key: UserOverrideKey,
    volume: f32,
    muted: bool,
) -> Result<()> {
    store.set_user_override_values(key, volume, muted)
}

pub fn remove_user_override(store: &mut ConfigStore, key: &UserOverrideKey) -> Result<()> {
    store
        .remove_user_override(key)
        .map(|_| ())
        .ok_or_else(|| EmumbleError::not_found(format!("user override '{key}'")))
}

// ---------------------------------------------------------------------------
// VDO.ninja & UI Settings Adapter (F17)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VdoPresetKind {
    P720_30,
    P720_60,
    P1080_30,
    P1080_60,
    Source,
    Custom { bitrate_kbps: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VdoEncoderKind {
    Auto,
    Nvenc,
    Vaapi,
    Qsv,
    Amf,
    MediaFoundation,
    Software,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiThemeKind {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiDensityKind {
    Compact,
    Standard,
}

impl From<VdoPresetKind> for VdoPreset {
    fn from(kind: VdoPresetKind) -> Self {
        match kind {
            VdoPresetKind::P720_30 => VdoPreset::P720_30,
            VdoPresetKind::P720_60 => VdoPreset::P720_60,
            VdoPresetKind::P1080_30 => VdoPreset::P1080_30,
            VdoPresetKind::P1080_60 => VdoPreset::P1080_60,
            VdoPresetKind::Source => VdoPreset::Source,
            VdoPresetKind::Custom { bitrate_kbps } => VdoPreset::Custom { bitrate_kbps },
        }
    }
}

impl From<VdoPreset> for VdoPresetKind {
    fn from(preset: VdoPreset) -> Self {
        match preset {
            VdoPreset::P720_30 => VdoPresetKind::P720_30,
            VdoPreset::P720_60 => VdoPresetKind::P720_60,
            VdoPreset::P1080_30 => VdoPresetKind::P1080_30,
            VdoPreset::P1080_60 => VdoPresetKind::P1080_60,
            VdoPreset::Source => VdoPresetKind::Source,
            VdoPreset::Custom { bitrate_kbps } => VdoPresetKind::Custom { bitrate_kbps },
        }
    }
}

impl From<VdoEncoderKind> for VdoEncoderPreference {
    fn from(enc: VdoEncoderKind) -> Self {
        match enc {
            VdoEncoderKind::Auto => VdoEncoderPreference::Auto,
            VdoEncoderKind::Nvenc => VdoEncoderPreference::Nvenc,
            VdoEncoderKind::Vaapi => VdoEncoderPreference::Vaapi,
            VdoEncoderKind::Qsv => VdoEncoderPreference::Qsv,
            VdoEncoderKind::Amf => VdoEncoderPreference::Amf,
            VdoEncoderKind::MediaFoundation => VdoEncoderPreference::MediaFoundation,
            VdoEncoderKind::Software => VdoEncoderPreference::Software,
        }
    }
}

impl From<VdoEncoderPreference> for VdoEncoderKind {
    fn from(enc: VdoEncoderPreference) -> Self {
        match enc {
            VdoEncoderPreference::Auto => VdoEncoderKind::Auto,
            VdoEncoderPreference::Nvenc => VdoEncoderKind::Nvenc,
            VdoEncoderPreference::Vaapi => VdoEncoderKind::Vaapi,
            VdoEncoderPreference::Qsv => VdoEncoderKind::Qsv,
            VdoEncoderPreference::Amf => VdoEncoderKind::Amf,
            VdoEncoderPreference::MediaFoundation => VdoEncoderKind::MediaFoundation,
            VdoEncoderPreference::Software => VdoEncoderKind::Software,
        }
    }
}

impl From<UiThemeKind> for UiTheme {
    fn from(theme: UiThemeKind) -> Self {
        match theme {
            UiThemeKind::Dark => UiTheme::Dark,
            UiThemeKind::Light => UiTheme::Light,
            UiThemeKind::System => UiTheme::System,
        }
    }
}

impl From<UiTheme> for UiThemeKind {
    fn from(theme: UiTheme) -> Self {
        match theme {
            UiTheme::Dark => UiThemeKind::Dark,
            UiTheme::Light => UiThemeKind::Light,
            UiTheme::System => UiThemeKind::System,
        }
    }
}

impl From<UiDensityKind> for UiDensity {
    fn from(density: UiDensityKind) -> Self {
        match density {
            UiDensityKind::Compact => UiDensity::Compact,
            UiDensityKind::Standard => UiDensity::Standard,
        }
    }
}

impl From<UiDensity> for UiDensityKind {
    fn from(density: UiDensity) -> Self {
        match density {
            UiDensity::Compact => UiDensityKind::Compact,
            UiDensity::Standard => UiDensityKind::Standard,
        }
    }
}

pub fn vdo_settings(store: &ConfigStore) -> &VdoSettings {
    store.vdo_settings()
}

pub fn set_vdo_settings(store: &mut ConfigStore, settings: VdoSettings) -> Result<()> {
    store.set_vdo_settings(settings)
}

pub fn make_turn_server(url: &str, username: &str, credential: &str) -> TurnServerConfig {
    TurnServerConfig {
        url: url.to_owned(),
        username: Some(username.to_owned()),
        credential: Some(credential.to_owned()),
    }
}

pub fn set_vdo_preset(settings: &mut VdoSettings, preset: VdoPresetKind) {
    settings.default_preset = preset.into();
}

pub fn vdo_preset(settings: &VdoSettings) -> VdoPresetKind {
    settings.default_preset.clone().into()
}

pub fn set_vdo_encoder(settings: &mut VdoSettings, encoder: VdoEncoderKind) {
    settings.preferred_encoder = encoder.into();
}

pub fn vdo_encoder(settings: &VdoSettings) -> VdoEncoderKind {
    settings.preferred_encoder.into()
}

pub fn ui_settings(store: &ConfigStore) -> &UiSettings {
    store.ui_settings()
}

pub fn set_ui_settings(store: &mut ConfigStore, settings: UiSettings) -> Result<()> {
    store.set_ui_settings(settings)
}

pub fn set_ui_theme(settings: &mut UiSettings, theme: UiThemeKind) {
    settings.theme = theme.into();
}

pub fn ui_theme(settings: &UiSettings) -> UiThemeKind {
    settings.theme.into()
}

pub fn set_ui_density(settings: &mut UiSettings, density: UiDensityKind) {
    settings.density = density.into();
}

pub fn ui_density(settings: &UiSettings) -> UiDensityKind {
    settings.density.into()
}

/// Captures raw file bytes of all 5 store files if they currently exist on disk.
pub fn snapshot_store_files(paths: &AppPaths) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let candidates = [
        paths.config_file(),
        paths.bookmarks_file(),
        paths.trusted_certs_file(),
        paths.identities_file(),
        paths.user_overrides_file(),
    ];
    let mut map = BTreeMap::new();
    for p in candidates {
        let content = fs::read(&p).ok();
        map.insert(p, content);
    }
    map
}
