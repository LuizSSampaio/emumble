#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn temp_root(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "emumble-{name}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&path).expect("create temp root");
    path
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent directory");
    }
    fs::write(path, content).expect("write fixture file");
}

fn write_executable(path: &Path, content: &str) {
    write_file(path, content);
    let mut permissions = fs::metadata(path).expect("stat script").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).expect("mark script executable");
}

struct PackageFixture {
    root: PathBuf,
    bin: PathBuf,
    ffmpeg: PathBuf,
}

impl PackageFixture {
    fn new(name: &str) -> Self {
        let root = temp_root(name);
        let script_src = workspace_root().join("packaging/windows/package.sh");
        let script_dst = root.join("packaging/windows/package.sh");
        write_file(&script_dst, "");
        fs::copy(script_src, &script_dst).expect("copy package.sh");

        write_file(&root.join("README.md"), "readme");
        write_file(&root.join("packaging/README.md"), "packaging readme");
        write_file(&root.join("LICENSE-MIT"), "mit");
        write_file(&root.join("LICENSE-APACHE"), "apache");
        write_file(&root.join("target/release/emumble.exe"), "fake-emumble");

        let ffmpeg = root.join("ffmpeg");
        write_file(&ffmpeg.join("bin/avcodec-63.dll"), "fake-avcodec");
        write_file(&ffmpeg.join("bin/avutil-61.dll"), "fake-avutil");

        let bin = root.join("bin");
        write_executable(
            &bin.join("zip"),
            r#"#!/usr/bin/env bash
set -euo pipefail
printf 'fake-zip' > "$2"
"#,
        );
        write_executable(
            &bin.join("makensis"),
            r#"#!/usr/bin/env bash
set -euo pipefail
out=""
for arg in "$@"; do
  case "${arg}" in
    -DOUTFILE=*) out="${arg#-DOUTFILE=}" ;;
  esac
done
if [[ -z "${out}" ]]; then
  echo "missing -DOUTFILE" >&2
  exit 1
fi
printf 'fake-installer' > "${out}"
"#,
        );

        Self { root, bin, ffmpeg }
    }

    fn run_package(&self, version: &str, ffmpeg_dir: Option<&Path>) -> Output {
        let path = match std::env::var_os("PATH") {
            Some(existing) => {
                let mut paths = vec![self.bin.clone()];
                paths.extend(std::env::split_paths(&existing));
                std::env::join_paths(paths).expect("join PATH")
            }
            None => self.bin.clone().into_os_string(),
        };
        let mut command = Command::new("bash");
        command
            .arg(self.root.join("packaging/windows/package.sh"))
            .arg(version)
            .current_dir(&self.root)
            .env("PATH", path);
        match ffmpeg_dir {
            Some(dir) => command.env("FFMPEG_DIR", dir),
            None => command.env_remove("FFMPEG_DIR"),
        };
        command.output().expect("run package.sh")
    }
}

impl Drop for PackageFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn windows_installer_installs_per_user_without_elevation() {
    let installer = fs::read_to_string(workspace_root().join("packaging/windows/installer.nsi"))
        .expect("read installer.nsi");
    assert!(installer.contains(r#"InstallDir "$LOCALAPPDATA\Programs\emumble""#));
    assert!(installer.contains(r#"InstallDirRegKey HKCU "Software\emumble" "InstallDir""#));
    assert!(installer.contains("RequestExecutionLevel user"));
    assert!(!installer.contains("RequestExecutionLevel admin"));
    assert!(!installer.contains("$PROGRAMFILES"));
    assert!(!installer.contains("HKLM"));
    assert!(
        installer.contains(
            r#"WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\emumble" "InstallLocation" "$INSTDIR""#
        )
    );
    assert!(installer.contains(
        r#"DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\emumble""#
    ));
    assert!(installer.contains(r#"DeleteRegKey HKCU "Software\emumble""#));
}

#[test]
fn windows_packaging_bundles_native_binary_and_ffmpeg_dlls() {
    let fixture = PackageFixture::new("win-pack-bundles");
    write_file(
        &fixture
            .root
            .join("target/x86_64-pc-windows-gnu/release/emumble.exe"),
        "stale-cross-build",
    );
    let version = "1.2.3-test";
    let output = fixture.run_package(version, Some(&fixture.ffmpeg));
    assert!(
        output.status.success(),
        "package.sh failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stage = fixture
        .root
        .join(format!("dist/work/emumble-{version}-windows-x64"));
    assert_eq!(
        fs::read_to_string(stage.join("emumble.exe")).expect("staged emumble.exe"),
        "fake-emumble"
    );
    for file in [
        "avcodec-63.dll",
        "avutil-61.dll",
        "README.md",
        "PACKAGING.md",
        "LICENSE-MIT",
        "LICENSE-APACHE",
    ] {
        assert!(stage.join(file).is_file(), "missing staged {file}");
    }

    let artifacts = fixture.root.join("dist/artifacts");
    for artifact in [
        format!("emumble-{version}-windows-x64-portable.zip"),
        format!("emumble-{version}-windows-x64-setup.exe"),
        "emumble-windows-x64.exe".to_string(),
    ] {
        assert!(
            artifacts.join(&artifact).is_file(),
            "missing artifact {artifact}"
        );
    }
}

#[test]
fn windows_packaging_fails_when_native_binary_or_ffmpeg_is_missing() {
    let fixture = PackageFixture::new("win-pack-missing-binary");
    fs::remove_file(fixture.root.join("target/release/emumble.exe")).expect("remove binary");
    let output = fixture.run_package("1.2.3-test", Some(&fixture.ffmpeg));
    assert!(
        !output.status.success(),
        "package.sh must fail when the native Windows binary is missing"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("missing Windows release binary"),
        "unexpected stderr: {stderr}"
    );

    let fixture = PackageFixture::new("win-pack-missing-ffmpeg");
    let output = fixture.run_package("1.2.3-test", None);
    assert!(
        !output.status.success(),
        "package.sh must fail when FFMPEG_DIR is missing"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("FFMPEG_DIR must point"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn release_workflow_builds_windows_packages_natively_on_windows() {
    let release = fs::read_to_string(workspace_root().join(".github/workflows/release.yml"))
        .expect("read release.yml");
    let start = release
        .find("windows-release:")
        .expect("windows-release job");
    let end = release[start..]
        .find("\n  publish:")
        .map(|offset| start + offset)
        .expect("publish job");
    let job = &release[start..end];
    assert!(job.contains("runs-on: windows-latest"));
    assert!(job.contains("packaging/windows/package.sh"));
    assert!(!job.contains("x86_64-pc-windows-gnu"));
    assert!(!job.contains("devenv"));
}
