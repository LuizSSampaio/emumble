use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use emumble_core::{AppPaths, TargetPlatform, UiWaker};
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

pub(super) fn current_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock after UNIX epoch")
        .as_secs() as i64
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
