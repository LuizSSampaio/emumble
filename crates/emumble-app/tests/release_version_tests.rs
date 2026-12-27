#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn job_section<'a>(workflow: &'a str, name: &str, next_job: &str) -> &'a str {
    let start = workflow
        .find(name)
        .unwrap_or_else(|| panic!("missing job {name}"));
    let end = workflow[start..]
        .find(next_job)
        .map(|offset| start + offset)
        .unwrap_or_else(|| panic!("missing job {next_job}"));
    &workflow[start..end]
}

#[test]
fn release_workflow_sets_updater_version_from_release_tag() {
    let release = fs::read_to_string(workspace_root().join(".github/workflows/release.yml"))
        .expect("read release.yml");
    let expected = "EMUMBLE_RELEASE_VERSION: ${{ needs.metadata.outputs.version }}";

    let linux = job_section(&release, "linux-release:", "\n  windows-release:");
    assert!(
        linux.contains(expected),
        "linux release build must receive the release tag version"
    );

    let windows = job_section(&release, "windows-release:", "\n  publish:");
    assert!(
        windows.contains(expected),
        "windows release build must receive the release tag version"
    );
}
