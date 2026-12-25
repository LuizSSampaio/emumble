use std::fs;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Workspace & Binary Inspection Helpers
// ---------------------------------------------------------------------------

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("e2e_tests/ lives directly under repo root")
        .to_path_buf()
}

pub fn crate_manifest_path(crate_dir_name: &str) -> PathBuf {
    repo_root()
        .join("crates")
        .join(crate_dir_name)
        .join("Cargo.toml")
}

pub fn compiled_emumble_binary() -> Option<PathBuf> {
    let bin_name = if cfg!(windows) {
        "emumble.exe"
    } else {
        "emumble"
    };
    let candidate = repo_root().join("target").join("debug").join(bin_name);
    candidate.is_file().then_some(candidate)
}

pub fn parse_toml_file(path: &Path) -> toml::Value {
    let raw = fs::read_to_string(path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()));
    toml::from_str(&raw)
        .unwrap_or_else(|err| panic!("failed to parse TOML {}: {err}", path.display()))
}

pub fn direct_dependency_names(manifest: &toml::Value) -> Vec<String> {
    let mut names = Vec::new();
    for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(table) = manifest.get(section).and_then(toml::Value::as_table) {
            names.extend(table.keys().cloned());
        }
    }
    names
}

pub fn lockfile_package_names() -> Vec<String> {
    let lock = parse_toml_file(&repo_root().join("Cargo.lock"));
    lock.get("package")
        .and_then(toml::Value::as_array)
        .map(|pkgs| {
            pkgs.iter()
                .filter_map(|p| p.get("name").and_then(toml::Value::as_str))
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub fn active_workspace_dependency_names() -> Vec<String> {
    let manifest_path = repo_root().join("Cargo.toml");
    let output = std::process::Command::new("cargo")
        .args([
            "tree",
            "--manifest-path",
            manifest_path
                .to_str()
                .expect("repo Cargo.toml path must be valid UTF-8"),
            "--workspace",
            "--target",
            "all",
            "--prefix",
            "none",
            "--edges",
            "normal,build,dev",
            "--locked",
        ])
        .output()
        .expect("run cargo tree on workspace");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut names: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(ToOwned::to_owned)
        .collect();
    names.sort();
    names.dedup();
    names
}
