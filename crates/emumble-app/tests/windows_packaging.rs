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
    compiler_lib: PathBuf,
    pthreads_bin: PathBuf,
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
        write_file(
            &root.join("target/x86_64-pc-windows-gnu/release/emumble.exe"),
            "fake-emumble",
        );

        let ffmpeg = root.join("ffmpeg");
        write_file(&ffmpeg.join("bin/avcodec-63.dll"), "fake-avcodec");
        write_file(&ffmpeg.join("bin/avutil-61.dll"), "fake-avutil");

        let compiler_lib = root.join("compiler-lib");
        write_file(&compiler_lib.join("libgcc_s_seh-1.dll"), "fake-libgcc");
        write_file(&compiler_lib.join("libstdc++-6.dll"), "fake-libstdcxx");

        let pthreads_bin = root.join("pthreads-bin");
        write_file(&pthreads_bin.join("libwinpthread-1.dll"), "fake-winpthread");

        let bin = root.join("bin");
        write_executable(
            &bin.join("x86_64-w64-mingw32-gcc"),
            r#"#!/usr/bin/env bash
set -euo pipefail
dll="${1#-print-file-name=}"
case "${dll}" in
  libgcc_s_seh-1.dll|libstdc++-6.dll)
    printf '%s\n' "${FAKE_COMPILER_LIB}/${dll}"
    ;;
  *)
    printf '%s\n' "${dll}"
    ;;
esac
"#,
        );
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

        Self {
            root,
            bin,
            ffmpeg,
            compiler_lib,
            pthreads_bin,
        }
    }

    fn run_package(&self, version: &str, pthreads_dir: Option<&Path>) -> Output {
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
            .env("PATH", path)
            .env("FFMPEG_DIR", &self.ffmpeg)
            .env("FAKE_COMPILER_LIB", &self.compiler_lib);
        match pthreads_dir {
            Some(dir) => command.env("MINGW_WINPTHREAD_DLL_DIR", dir),
            None => command.env_remove("MINGW_WINPTHREAD_DLL_DIR"),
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
fn windows_packaging_bundles_winpthread_from_mingw_pthreads_dir() {
    let fixture = PackageFixture::new("win-pack-bundles");
    let version = "1.2.3-test";
    let output = fixture.run_package(version, Some(&fixture.pthreads_bin));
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
        fs::read_to_string(stage.join("libwinpthread-1.dll")).expect("staged libwinpthread-1.dll"),
        "fake-winpthread"
    );
    for file in [
        "emumble.exe",
        "libgcc_s_seh-1.dll",
        "libstdc++-6.dll",
        "avcodec-63.dll",
        "avutil-61.dll",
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
fn windows_packaging_fails_when_required_mingw_runtime_dll_is_missing() {
    let fixture = PackageFixture::new("win-pack-missing");
    let output = fixture.run_package("1.2.3-test", None);
    assert!(
        !output.status.success(),
        "package.sh must fail when a required MinGW runtime DLL is missing"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("libwinpthread-1.dll") && stderr.contains("MINGW_WINPTHREAD_DLL_DIR"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn devenv_exposes_mingw_pthreads_dir_for_windows_packaging() {
    let devenv = fs::read_to_string(workspace_root().join("devenv.nix")).expect("read devenv.nix");
    assert!(
        devenv.contains("MINGW_WINPTHREAD_DLL_DIR = \"${mingwPkgs.windows.pthreads}/bin\""),
        "devenv.nix must export MINGW_WINPTHREAD_DLL_DIR from windows.pthreads/bin \
         (libtool installs the Winpthreads DLL there)"
    );
}
