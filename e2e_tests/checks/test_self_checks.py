"""Isolated self-tests for all 49 structural checks and run_e2e.sh.

Zero mocking of check functions under test: every check executes against real
TemporaryDirectory Cargo workspaces backed by a local vendored CARGO_HOME
(zero network access, zero reliance on ~/.cargo or /opt/cargo).
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

CHECKS_DIR = Path(__file__).resolve().parent
E2E_DIR = CHECKS_DIR.parent
if str(E2E_DIR) not in sys.path:
    sys.path.insert(0, str(E2E_DIR))

from checks import ALL_TIERS, get_check_map, get_registered_ids  # noqa: E402
from checks.common import CheckContext, RUNE_PINNED_REV  # noqa: E402


def _sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _write_vendored_crate(
    vendor_dir: Path,
    name: str,
    version: str,
    cargo_toml: str,
    lib_rs: str = "pub fn marker() {}\n",
) -> None:
    crate_dir = vendor_dir / name
    src_dir = crate_dir / "src"
    src_dir.mkdir(parents=True, exist_ok=True)
    toml_path = crate_dir / "Cargo.toml"
    lib_path = src_dir / "lib.rs"
    toml_path.write_text(cargo_toml, encoding="utf-8")
    lib_path.write_text(lib_rs, encoding="utf-8")
    checksum = {
        "files": {
            "Cargo.toml": _sha256_file(toml_path),
            "src/lib.rs": _sha256_file(lib_path),
        },
        "package": None,
    }
    (crate_dir / ".cargo-checksum.json").write_text(json.dumps(checksum), encoding="utf-8")


def _build_vendor_and_cargo_home(base_dir: Path) -> Path:
    vendor_dir = base_dir / "vendor"
    cargo_home = base_dir / "cargo_home"
    vendor_dir.mkdir(parents=True, exist_ok=True)
    cargo_home.mkdir(parents=True, exist_ok=True)

    _write_vendored_crate(
        vendor_dir,
        "rune",
        "0.0.1",
        '[package]\nname = "rune"\nversion = "0.0.1"\nedition = "2024"\n',
        "pub fn run() {}\n",
    )
    _write_vendored_crate(
        vendor_dir,
        "aws-lc-rs",
        "1.20.0",
        '[package]\nname = "aws-lc-rs"\nversion = "1.20.0"\nedition = "2024"\n',
    )
    _write_vendored_crate(
        vendor_dir,
        "ring",
        "0.17.14",
        '[package]\nname = "ring"\nversion = "0.17.14"\nedition = "2024"\n\n[features]\nalloc = []\nstd = ["alloc"]\n',
    )
    _write_vendored_crate(
        vendor_dir,
        "rustls-webpki",
        "0.103.17",
        (
            '[package]\nname = "rustls-webpki"\nversion = "0.103.17"\nedition = "2024"\n\n'
            '[features]\ndefault = ["std"]\nalloc = ["ring?/alloc"]\nstd = ["alloc"]\n'
            'aws_lc_rs = ["dep:aws-lc-rs"]\naws-lc-rs = ["aws_lc_rs"]\nring = ["dep:ring"]\n\n'
            '[dependencies]\naws-lc-rs = { version = "1.20.0", optional = true }\n'
            'ring = { version = "0.17.14", optional = true }\n'
        ),
    )
    _write_vendored_crate(
        vendor_dir,
        "rustls",
        "0.23.49",
        (
            '[package]\nname = "rustls"\nversion = "0.23.49"\nedition = "2024"\n\n'
            '[features]\ndefault = ["ring", "std", "logging", "tls12"]\n'
            'aws_lc_rs = ["dep:aws-lc-rs", "rustls-webpki/aws_lc_rs"]\n'
            'aws-lc-rs = ["aws_lc_rs"]\n'
            'ring = ["dep:ring", "rustls-webpki/ring"]\n'
            'std = ["rustls-webpki/std"]\nlogging = []\ntls12 = []\n\n'
            '[dependencies]\n'
            'rustls-webpki = { version = "0.103.17", default-features = false, features = ["alloc"] }\n'
            'aws-lc-rs = { version = "1.20.0", optional = true }\n'
            'ring = { version = "0.17.14", optional = true }\n'
        ),
    )

    (cargo_home / "config.toml").write_text(
        (
            '[source.crates-io]\n'
            'replace-with = "vendored-sources"\n\n'
            '[source."https://github.com/anomalyco/rune"]\n'
            'git = "https://github.com/anomalyco/rune"\n'
            'replace-with = "vendored-sources"\n\n'
            '[source.vendored-sources]\n'
            f'directory = "{vendor_dir.as_posix()}"\n'
        ),
        encoding="utf-8",
    )
    return cargo_home


COMPLIANT_DEVENV_NIX = """{ pkgs, lib, config, inputs, ... }:

let
  # Runtime libraries loaded via dlopen
  linuxRuntimeLibs = with pkgs; [
    vulkan-loader
    libGL
    wayland
    libxkbcommon
    xorg.libX11
    xorg.libXext
    xorg.libXfixes
    xorg.libXrandr
    xorg.libXcomposite
    xorg.libXcursor
    xorg.libXi
    xorg.libxcb
    alsa-lib
    libpulseaudio
    pipewire
  ];
in
{
  languages.rust = {
    enable = true;
    channel = "stable";
    targets = [
      "x86_64-unknown-linux-gnu"
      "x86_64-pc-windows-gnu"
    ];
    components = [
      "rustc"
      "cargo"
      "clippy"
      "rustfmt"
    ];
  };

  packages = with pkgs; [
    git
    pkg-config
    cmake
    protobuf
    nasm
    llvmPackages.clang
    ffmpeg.dev
    pipewire.dev
    libpulseaudio
    alsa-lib
    libopus
    dbus
    xorg.libX11
    xorg.libXext
    xorg.libXfixes
    xorg.libXrandr
    xorg.libXcomposite
    xorg.libXcursor
    xorg.libXi
    xorg.libxcb
    wayland
    libxkbcommon
    pkgsCross.mingwW64.stdenv.cc
  ];

  env = {
    LD_LIBRARY_PATH = lib.makeLibraryPath linuxRuntimeLibs;
    LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "${pkgs.pkgsCross.mingwW64.stdenv.cc}/bin/x86_64-w64-mingw32-gcc";
    CC_x86_64_pc_windows_gnu = "${pkgs.pkgsCross.mingwW64.stdenv.cc}/bin/x86_64-w64-mingw32-gcc";
    CXX_x86_64_pc_windows_gnu = "${pkgs.pkgsCross.mingwW64.stdenv.cc}/bin/x86_64-w64-mingw32-g++";
    AR_x86_64_pc_windows_gnu = "${pkgs.pkgsCross.mingwW64.stdenv.cc.bintools.bintools_bin}/bin/x86_64-w64-mingw32-ar";
    AWS_LC_SYS_PREBUILT_NASM = "1";
    FFMPEG_DIR = "/opt/ffmpeg-mingw";
    PKG_CONFIG_ALLOW_CROSS = "1";
  };

  scripts = {
    check-linux.exec = ''
      cargo check --target x86_64-unknown-linux-gnu "$@"
    '';
    check-windows.exec = ''
      cargo check --target x86_64-pc-windows-gnu "$@"
    '';
    build-windows.exec = ''
      cargo build --target x86_64-pc-windows-gnu "$@"
    '';
  };

  enterTest = ''
    rustc --version
    cargo --version
    x86_64-w64-mingw32-gcc --version
    pkg-config --modversion opus alsa
    protoc --version
    nasm --version
  '';
}
"""

COMPLIANT_DEVENV_YAML = """inputs:
  nixpkgs:
    url: github:cachix/devenv-nixpkgs/rolling
  rust-overlay:
    url: github:oxalica/rust-overlay
    inputs:
      nixpkgs:
        follows: nixpkgs
"""

COMPLIANT_DEVENV_LOCK = {
    "nodes": {
        "devenv": {"locked": {"rev": "1111"}},
        "nixpkgs": {"locked": {"rev": "2222"}},
        "rust-overlay": {"locked": {"rev": "3333"}},
        "root": {
            "inputs": {
                "devenv": "devenv",
                "nixpkgs": "nixpkgs",
                "rust-overlay": "rust-overlay",
            }
        },
    },
    "root": "root",
    "version": 7,
}

COMPLIANT_CI_YML = """name: CI

on:
  push:
    branches: [master]
  pull_request:

jobs:
  linux:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Check formatting
        run: cargo fmt --all -- --check
      - name: Clippy
        run: cargo clippy --workspace --all-targets -- -D warnings
      - name: Workspace tests
        run: cargo test --workspace
      - name: Linux check
        run: cargo check --workspace --target x86_64-unknown-linux-gnu

  windows-mingw:
    runs-on: ubuntu-latest
    env:
      AWS_LC_SYS_PREBUILT_NASM: "1"
    steps:
      - uses: actions/checkout@v4
      - name: Install MinGW and NASM
        run: sudo apt-get update && sudo apt-get install -y gcc-mingw-w64-x86-64 nasm
      - name: Add Windows GNU target
        run: rustup target add x86_64-pc-windows-gnu
      - name: Cross-check Windows target
        run: cargo check --workspace --target x86_64-pc-windows-gnu
"""

COMPLIANT_CARGO_CONFIG = """[target.x86_64-pc-windows-gnu]
linker = "x86_64-w64-mingw32-gcc"
ar = "x86_64-w64-mingw32-ar"
"""

COMPLIANT_APP_MAIN_RS = """use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

fn main() {
    let mut args = env::args().skip(1);
    let mut tree_out: Option<PathBuf> = None;
    let mut snap_out: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                eprintln!("usage: emumble [OPTIONS]");
                process::exit(0);
            }
            "--tree" => {
                if let Some(p) = args.next() {
                    tree_out = Some(PathBuf::from(p));
                }
            }
            "--snap" => {
                if let Some(p) = args.next() {
                    snap_out = Some(PathBuf::from(p));
                }
            }
            "--settle" => {}
            _ => {}
        }
    }

    if let Some(path) = tree_out {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&path, r#"{"elements":[],"accessibility":[]}"#);
        process::exit(0);
    }

    if let Some(path) = snap_out {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut png = Vec::from(b"\\x89PNG\\r\\n\\x1a\\n".as_slice());
        png.extend_from_slice(b"FAKEPNGDATA");
        let _ = fs::write(&path, png);
        process::exit(0);
    }

    let disp = env::var("DISPLAY").unwrap_or_default();
    let wayland = env::var("WAYLAND_DISPLAY").unwrap_or_default();
    if disp.is_empty() && wayland.is_empty() {
        eprintln!("event loop: failed to connect to Wayland and X11");
        process::exit(1);
    }
}
"""


def _write_compliant_repo(repo_root: Path) -> None:
    repo_root.mkdir(parents=True, exist_ok=True)
    (repo_root / "Cargo.toml").write_text(
        """[workspace]
resolver = "3"
members = [
    "crates/emumble-core",
    "crates/emumble-mumble",
    "crates/emumble-audio",
    "crates/emumble-media",
    "crates/emumble-vdo",
    "crates/emumble-app",
]
exclude = ["e2e_tests"]
default-members = ["crates/emumble-app"]

[workspace.package]
version = "0.1.0"
edition = "2024"

[workspace.dependencies]
emumble-core = { path = "crates/emumble-core" }
emumble-mumble = { path = "crates/emumble-mumble" }
emumble-audio = { path = "crates/emumble-audio" }
emumble-media = { path = "crates/emumble-media" }
emumble-vdo = { path = "crates/emumble-vdo" }
rune = { git = "https://github.com/anomalyco/rune" }
rustls = { version = "0.23", default-features = false, features = ["aws_lc_rs", "logging", "std", "tls12"] }
""",
        encoding="utf-8",
    )

    crates = repo_root / "crates"

    # emumble-core (with false-positive guard comments/strings for set_var)
    core = crates / "emumble-core"
    (core / "src").mkdir(parents=True, exist_ok=True)
    (core / "Cargo.toml").write_text(
        '[package]\nname = "emumble-core"\nversion.workspace = true\nedition.workspace = true\n',
        encoding="utf-8",
    )
    (core / "src" / "lib.rs").write_text(
        (
            "//! Core domain crate.\n\n"
            "/// Returns project marker without calling std::env::set_var.\n"
            "pub fn core_id() -> &'static str {\n"
            '    let _ignored = "std::env::set_var(\\"X\\", \\"1\\")";\n'
            '    "emumble-core"\n'
            "}\n\n"
            "#[cfg(test)]\n"
            "mod tests {\n"
            "    use super::core_id;\n\n"
            "    #[test]\n"
            "    fn core_id_works() {\n"
            '        assert_eq!(core_id(), "emumble-core");\n'
            "    }\n"
            "}\n"
        ),
        encoding="utf-8",
    )

    # emumble-mumble (depends on emumble-core + rustls, with #[cfg(test)] todo! guard)
    mumble = crates / "emumble-mumble"
    (mumble / "src").mkdir(parents=True, exist_ok=True)
    (mumble / "Cargo.toml").write_text(
        (
            '[package]\nname = "emumble-mumble"\nversion.workspace = true\nedition.workspace = true\n\n'
            "[dependencies]\nemumble-core.workspace = true\nrustls.workspace = true\n"
        ),
        encoding="utf-8",
    )
    (mumble / "src" / "lib.rs").write_text(
        (
            "//! Mumble protocol crate.\n\n"
            "/// Marker referencing core.\n"
            "pub fn mumble_ok() -> &'static str {\n"
            "    // todo!() and unimplemented!() inside comments must be ignored.\n"
            '    let _msg = "todo!() inside string";\n'
            "    let _ = rustls::marker;\n"
            "    emumble_core::core_id()\n"
            "}\n\n"
            "#[cfg(test)]\n"
            "mod tests {\n"
            "    use super::mumble_ok;\n\n"
            "    #[test]\n"
            "    fn test_mumble() {\n"
            '        if false {\n            todo!();\n        }\n'
            '        assert_eq!(mumble_ok(), "emumble-core");\n'
            "    }\n"
            "}\n"
        ),
        encoding="utf-8",
    )

    # emumble-audio (with parent #[cfg(target_os = "linux")] mod linux_ffi; guard)
    audio = crates / "emumble-audio"
    (audio / "src").mkdir(parents=True, exist_ok=True)
    (audio / "Cargo.toml").write_text(
        (
            '[package]\nname = "emumble-audio"\nversion.workspace = true\nedition.workspace = true\n\n'
            "[dependencies]\nemumble-core.workspace = true\n"
        ),
        encoding="utf-8",
    )
    (audio / "src" / "lib.rs").write_text(
        (
            "//! Audio crate.\n\n"
            '#[cfg(target_os = "linux")]\n'
            "mod linux_ffi;\n\n"
            "/// Audio marker.\n"
            "pub fn audio_ok() -> &'static str {\n"
            "    emumble_core::core_id()\n"
            "}\n"
        ),
        encoding="utf-8",
    )
    (audio / "src" / "linux_ffi.rs").write_text(
        (
            "#[allow(dead_code)]\n"
            "pub unsafe fn touch() {\n"
            "    let _x = 1;\n"
            "}\n"
        ),
        encoding="utf-8",
    )

    # emumble-media (with item-level #[cfg(target_os = "linux")] unsafe block)
    media = crates / "emumble-media"
    (media / "src").mkdir(parents=True, exist_ok=True)
    (media / "Cargo.toml").write_text(
        (
            '[package]\nname = "emumble-media"\nversion.workspace = true\nedition.workspace = true\n\n'
            "[dependencies]\nemumble-core.workspace = true\n"
        ),
        encoding="utf-8",
    )
    (media / "src" / "lib.rs").write_text(
        (
            "//! Media crate.\n\n"
            "/// Media marker.\n"
            "pub fn media_ok() -> &'static str {\n"
            "    let _sample: i32 = 1;\n"
            '    #[cfg(target_os = "linux")]\n'
            "    {\n"
            "        // Safe gated block\n"
            "        unsafe {\n"
            "            let _v = (&raw const _sample).read();\n"
            "        }\n"
            "    }\n"
            "    emumble_core::core_id()\n"
            "}\n"
        ),
        encoding="utf-8",
    )

    # emumble-vdo
    vdo = crates / "emumble-vdo"
    (vdo / "src").mkdir(parents=True, exist_ok=True)
    (vdo / "Cargo.toml").write_text(
        (
            '[package]\nname = "emumble-vdo"\nversion.workspace = true\nedition.workspace = true\n\n'
            "[dependencies]\nemumble-core.workspace = true\n"
        ),
        encoding="utf-8",
    )
    (vdo / "src" / "lib.rs").write_text(
        (
            "//! VDO crate.\n\n"
            "/// VDO marker.\n"
            "pub fn vdo_ok() -> &'static str {\n"
            "    emumble_core::core_id()\n"
            "}\n"
        ),
        encoding="utf-8",
    )

    # emumble-app
    app = crates / "emumble-app"
    (app / "src").mkdir(parents=True, exist_ok=True)
    (app / "Cargo.toml").write_text(
        (
            '[package]\nname = "emumble-app"\nversion.workspace = true\nedition.workspace = true\n\n'
            '[lib]\nname = "emumble_app"\npath = "src/lib.rs"\n\n'
            '[[bin]]\nname = "emumble"\npath = "src/main.rs"\n\n'
            "[dependencies]\n"
            "emumble-core.workspace = true\n"
            "emumble-mumble.workspace = true\n"
            "emumble-audio.workspace = true\n"
            "emumble-media.workspace = true\n"
            "emumble-vdo.workspace = true\n"
            "rune.workspace = true\n"
            "rustls.workspace = true\n"
        ),
        encoding="utf-8",
    )
    (app / "src" / "lib.rs").write_text(
        (
            "//! App library.\n\n"
            "/// State marker.\n"
            "#[derive(Debug, Default)]\n"
            "pub struct AppState {\n"
            "    pub connected: bool,\n"
            "}\n"
        ),
        encoding="utf-8",
    )
    (app / "src" / "main.rs").write_text(COMPLIANT_APP_MAIN_RS, encoding="utf-8")

    # Standalone e2e_tests crate inside fixture
    e2e = repo_root / "e2e_tests"
    (e2e / "tests").mkdir(parents=True, exist_ok=True)
    (e2e / "Cargo.toml").write_text(
        (
            "[workspace]\n\n"
            '[package]\nname = "emumble-e2e"\nversion = "0.1.0"\nedition = "2024"\n\n'
            '[dependencies]\nemumble-core = { path = "../crates/emumble-core" }\n'
        ),
        encoding="utf-8",
    )
    (e2e / "tests" / "smoke.rs").write_text(
        (
            "#[test]\nfn e2e_t1_smoke() {}\n"
            "#[test]\nfn e2e_t2_smoke() {}\n"
            "#[test]\nfn e2e_t3_smoke() {}\n"
            "#[test]\nfn e2e_t4_smoke() {}\n"
        ),
        encoding="utf-8",
    )

    # Config, Nix, CI files
    (repo_root / ".cargo").mkdir(parents=True, exist_ok=True)
    (repo_root / ".cargo" / "config.toml").write_text(COMPLIANT_CARGO_CONFIG, encoding="utf-8")
    (repo_root / "devenv.nix").write_text(COMPLIANT_DEVENV_NIX, encoding="utf-8")
    (repo_root / "devenv.yaml").write_text(COMPLIANT_DEVENV_YAML, encoding="utf-8")
    (repo_root / "devenv.lock").write_text(json.dumps(COMPLIANT_DEVENV_LOCK, indent=2), encoding="utf-8")
    (repo_root / ".github" / "workflows").mkdir(parents=True, exist_ok=True)
    (repo_root / ".github" / "workflows" / "ci.yml").write_text(COMPLIANT_CI_YML, encoding="utf-8")


def _generate_lockfile_with_pinned_rune(repo_root: Path, env: dict[str, str]) -> None:
    """Pre-seed pinned rune git source then complete Cargo.lock from vendored sources."""
    lock_path = repo_root / "Cargo.lock"
    # Cargo requires git sources replaced by a vendored directory source to
    # already have a locked revision entry in Cargo.lock before resolving.
    lock_path.write_text(
        (
            "# This file is automatically @generated by Cargo.\n"
            "# It is not intended for manual editing.\n"
            "version = 4\n\n"
            "[[package]]\n"
            'name = "rune"\n'
            'version = "0.0.1"\n'
            f'source = "git+https://github.com/anomalyco/rune#{RUNE_PINNED_REV}"\n'
        ),
        encoding="utf-8",
    )
    res = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--manifest-path", str(repo_root / "Cargo.toml")],
        cwd=str(repo_root),
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    if res.returncode != 0:
        raise RuntimeError(
            f"cargo metadata failed while completing Cargo.lock (rc={res.returncode}):\n"
            f"STDOUT:\n{res.stdout}\nSTDERR:\n{res.stderr}"
        )
    lock_txt = lock_path.read_text(encoding="utf-8")
    expected_src = f'source = "git+https://github.com/anomalyco/rune#{RUNE_PINNED_REV}"'
    if expected_src not in lock_txt:
        raise RuntimeError(f"Generated Cargo.lock lost pinned rune revision:\n{lock_txt}")


class SelfChecksTestSuite(unittest.TestCase):
    _tmpdir: tempfile.TemporaryDirectory[str]
    _cargo_home: Path
    _compliant_repo: Path
    _base_env: dict[str, str]

    @classmethod
    def setUpClass(cls) -> None:
        cls._tmpdir = tempfile.TemporaryDirectory()
        root = Path(cls._tmpdir.name)
        cls._cargo_home = _build_vendor_and_cargo_home(root)
        cls._compliant_repo = root / "compliant_repo"
        _write_compliant_repo(cls._compliant_repo)

        cls._base_env = dict(os.environ)
        cls._base_env["CARGO_HOME"] = str(cls._cargo_home)
        cls._base_env.pop("CARGO_TARGET_DIR", None)

        _generate_lockfile_with_pinned_rune(cls._compliant_repo, cls._base_env)
        # Format fixture cleanly so cargo fmt --all --check passes
        subprocess.run(
            ["cargo", "fmt", "--manifest-path", str(cls._compliant_repo / "Cargo.toml"), "--all"],
            cwd=str(cls._compliant_repo),
            env=cls._base_env,
            check=True,
            capture_output=True,
            text=True,
        )

    @classmethod
    def tearDownClass(cls) -> None:
        cls._tmpdir.cleanup()

    def _ctx(self, repo: Path | None = None, strict_env: bool = False, structural_only: bool = False, extra_env: dict[str, str] | None = None) -> CheckContext:
        env = dict(self._base_env)
        if extra_env:
            env.update(extra_env)
        return CheckContext(
            repo_root=repo or self._compliant_repo,
            strict_env=strict_env,
            structural_only=structural_only,
            env=env,
        )

    def _copy_repo_without_target(self, dest: Path) -> Path:
        shutil.copytree(
            self._compliant_repo,
            dest,
            ignore=shutil.ignore_patterns("target"),
        )
        return dest

    def _assert_check_fails(self, repo: Path, check_id: str, **ctx_kwargs) -> None:
        check_map = get_check_map()
        _, fn = check_map[check_id]
        res = fn(self._ctx(repo, **ctx_kwargs))
        self.assertEqual(res.status, "FAIL", f"{check_id} unexpectedly returned {res.status}: {res.summary}")

    def test_00_exact_49_checks_registered(self) -> None:
        ids = get_registered_ids()
        self.assertEqual(len(ids), 49)
        self.assertEqual(len(set(ids)), 49)
        self.assertEqual(len(ALL_TIERS[1].CHECKS), 23)
        self.assertEqual(len(ALL_TIERS[2].CHECKS), 22)
        self.assertEqual(len(ALL_TIERS[3].CHECKS), 3)
        self.assertEqual(len(ALL_TIERS[4].CHECKS), 1)

    def test_01_all_49_checks_pass_on_compliant_fixture(self) -> None:
        ctx = self._ctx()
        check_map = get_check_map()
        for cid, (_, fn) in check_map.items():
            with self.subTest(check_id=cid):
                res = fn(ctx)
                self.assertEqual(
                    res.status,
                    "PASS",
                    f"{cid} failed on compliant fixture: {res.summary}\n{res.details}",
                )

    def test_02_f1_tier1_mutations(self) -> None:
        # T1-F1-01: resolver = "2" & missing exclude
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "Cargo.toml").read_text(encoding="utf-8").replace('resolver = "3"', 'resolver = "2"')
            (r / "Cargo.toml").write_text(ct, encoding="utf-8")
            self._assert_check_fails(r, "T1-F1-01")

        # T1-F1-02: legacy root src/ present
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "src").mkdir()
            (r / "src" / "main.rs").write_text("fn main() {}\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F1-02")

        # T1-F1-03: rune leaked into emumble-core
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-core" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-core" / "Cargo.toml").write_text(ct + "\n[dependencies]\nrune.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F1-03")

        # T1-F1-04: wrong Cargo.lock rune rev
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lk = (r / "Cargo.lock").read_text(encoding="utf-8").replace(RUNE_PINNED_REV, "0000000000000000000000000000000000000000")
            (r / "Cargo.lock").write_text(lk, encoding="utf-8")
            self._assert_check_fails(r, "T1-F1-04")

        # T1-F1-05: unformatted file
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "crates" / "emumble-core" / "src" / "lib.rs").write_text("pub fn   bad_fmt(  ) -> i32 {   1 }\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F1-05")

    def test_03_f3_tier1_mutations(self) -> None:
        # T1-F3-01: sibling dep emumble-mumble -> emumble-audio
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-mumble" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-mumble" / "Cargo.toml").write_text(ct + "emumble-audio.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F3-01")

        # T1-F3-02: failing unit test in emumble-audio
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-audio" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + "\n#[cfg(test)] mod t { #[test] fn fail() { panic!(\"boom\"); } }\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F3-02")

        # T1-F3-03: broken compile in emumble-media breaks cargo doc
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-media" / "src" / "lib.rs"
            lib.write_text("pub fn broken( -> {}\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F3-03")

        # T1-F3-05: clippy warning (-D warnings) in emumble-vdo
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-vdo" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + "\npub fn warn_me(x: bool) -> bool { if x == true { true } else { false } }\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F3-05")

    def test_04_f6_f7_tier1_mutations(self) -> None:
        # T1-F6-01: ffmpeg commented out
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace("ffmpeg.dev", "# ffmpeg.dev")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T1-F6-01")

        # T1-F6-02: libpulseaudio removed from packages (kept only in linuxRuntimeLibs)
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8")
            head, tail = nix.split("packages = with pkgs; [", 1)
            tail = tail.replace("libpulseaudio", "", 1)
            (r / "devenv.nix").write_text(head + "packages = with pkgs; [" + tail, encoding="utf-8")
            self._assert_check_fails(r, "T1-F6-02")

        # T1-F6-03: missing xorg.libXcomposite in packages
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace("xorg.libXcomposite", "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T1-F6-03")

        # T1-F6-04: missing LIBCLANG_PATH
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace('LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";', "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T1-F6-04")

        # T1-F6-05: broken cargo check on x86_64-unknown-linux-gnu
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "crates" / "emumble-core" / "src" / "lib.rs").write_text("pub fn bad() { let x: i32 = \"nope\"; }\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F6-05")

        # T1-F7-01: wrong linker in .cargo/config.toml
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / ".cargo" / "config.toml").write_text('[target.x86_64-pc-windows-gnu]\nlinker = "gcc"\nar = "ar"\n', encoding="utf-8")
            self._assert_check_fails(r, "T1-F7-01")

        # T1-F7-02: missing nasm & AWS_LC_SYS_PREBUILT_NASM
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8")
            nix = nix.replace("    nasm\n", "").replace('    AWS_LC_SYS_PREBUILT_NASM = "1";\n', "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T1-F7-02")

        # T1-F7-03: missing FFMPEG_DIR
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace('    FFMPEG_DIR = "/opt/ffmpeg-mingw";\n', "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T1-F7-03")

        # T1-F7-04 & T2-F7-01: active ring feature on rustls
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "Cargo.toml").read_text(encoding="utf-8").replace('"tls12"]', '"tls12", "ring"]')
            (r / "Cargo.toml").write_text(ct, encoding="utf-8")
            self._assert_check_fails(r, "T1-F7-04")
            self._assert_check_fails(r, "T2-F7-01")

    def test_05_f8_tier1_mutations_and_no_ruby_path(self) -> None:
        # T1-F8-01 passes even when ruby is absent from PATH!
        no_ruby_bin = Path(self._tmpdir.name) / "no_ruby_bin"
        no_ruby_bin.mkdir(exist_ok=True)
        for tool in ("cargo", "rustc", "timeout"):
            found = shutil.which(tool)
            if found:
                dst = no_ruby_bin / tool
                if not dst.exists():
                    dst.symlink_to(found)
        res_no_ruby = get_check_map()["T1-F8-01"][1](
            self._ctx(extra_env={"PATH": str(no_ruby_bin)})
        )
        self.assertEqual(res_no_ruby.status, "PASS")

        # T1-F8-01 fails on invalid YAML (tested BOTH with ruby absent and normal PATH)
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / ".github" / "workflows" / "ci.yml").write_text("name: CI\n\tbad_tab: true\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F8-01", extra_env={"PATH": str(no_ruby_bin)})
            self._assert_check_fails(r, "T1-F8-01")

        # T1-F8-02: missing pull_request trigger
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace("  pull_request:\n", "")
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T1-F8-02")

        # T1-F8-03: missing cargo fmt --check
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace("cargo fmt --all -- --check", "echo skipped")
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T1-F8-03")

        # T1-F8-04: missing Windows job, plus verify strategy.matrix form passes!
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            matrix_ci = """name: CI
on: [push, pull_request]
jobs:
  check:
    runs-on: ubuntu-latest
    strategy:
      matrix:
        target: [x86_64-unknown-linux-gnu, x86_64-pc-windows-gnu]
    steps:
      - uses: actions/checkout@v4
      - run: cargo fmt --all --check
      - run: cargo clippy --workspace --all-targets -- -D warnings
      - run: cargo test --workspace
      - run: sudo apt-get install -y gcc-mingw-w64-x86-64 nasm && rustup target add ${{ matrix.target }}
      - run: cargo check --workspace --target ${{ matrix.target }}
"""
            (r / ".github" / "workflows" / "ci.yml").write_text(matrix_ci, encoding="utf-8")
            self.assertEqual(get_check_map()["T1-F8-04"][1](self._ctx(r)).status, "PASS")
            self.assertEqual(get_check_map()["T2-F8-03"][1](self._ctx(r)).status, "PASS")

            no_win_ci = matrix_ci.replace(", x86_64-pc-windows-gnu", "")
            (r / ".github" / "workflows" / "ci.yml").write_text(no_win_ci, encoding="utf-8")
            self._assert_check_fails(r, "T1-F8-04")

        # T1-F8-05: failing workspace test
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-core" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + "\n#[cfg(test)] mod t2 { #[test] fn bad() { panic!(\"x\"); } }\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F8-05")

    def test_06_tier2_f1_f3_mutations(self) -> None:
        # T2-F1-01: BOTH normal cycle (cargo metadata rc=101) AND dev-deps cycle (cargo metadata rc=0 + DFS)
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-core" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-core" / "Cargo.toml").write_text(ct + "\n[dependencies]\nemumble-mumble.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-01")

        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-core" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-core" / "Cargo.toml").write_text(ct + "\n[dev-dependencies]\nemumble-mumble.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-01")

        # T2-F1-02: rune leaked into emumble-vdo
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-vdo" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-vdo" / "Cargo.toml").write_text(ct + "rune.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-02")

        # T2-F1-03: std::env::set_var in crates/
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-core" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + '\n#[cfg(test)] mod s { #[test] fn bad() { unsafe { std::env::set_var("A", "B"); } } }\n', encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-03")

        # T2-F1-04: missing e2e_tests/Cargo.toml (SKIP when structural_only, FAIL when strict_env or not structural_only) & missing [workspace]
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "e2e_tests" / "Cargo.toml").unlink()
            res_skip = get_check_map()["T2-F1-04"][1](self._ctx(r, structural_only=True, strict_env=False))
            self.assertEqual(res_skip.status, "SKIP")
            self._assert_check_fails(r, "T2-F1-04", structural_only=True, strict_env=True)
            self._assert_check_fails(r, "T2-F1-04", structural_only=False, strict_env=False)

            (r / "e2e_tests" / "Cargo.toml").write_text('[package]\nname = "x"\nversion = "0.1.0"\nedition = "2024"\n', encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-04")

        # T2-F1-05: rustls leaked into emumble-core
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-core" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-core" / "Cargo.toml").write_text(ct + "\n[dependencies]\nrustls.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-05")

        # T2-F3-01: todo!() in runtime domain code
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-vdo" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + "\npub fn pending() { todo!() }\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F3-01")

        # T2-F3-02: ungated unsafe and ungated extern "C"
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-audio" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + "\npub fn bad_unsafe() { unsafe { let _x = 1; } }\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F3-02")

        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-media" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + '\nunsafe extern "C" { fn native_call(); }\n', encoding="utf-8")
            self._assert_check_fails(r, "T2-F3-02")

        # T2-F3-04: broken isolated domain crate check
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "crates" / "emumble-media" / "src" / "lib.rs").write_text("pub fn bad() { let x: u32 = true; }\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F3-04")

    def test_07_tier2_f6_f7_f8_mutations(self) -> None:
        # T2-F6-01: unbalanced Nix delimiter / unclosed '' string
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "devenv.nix").write_text("{ pkgs, ... }: {\n  packages = [\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F6-01")

        # T2-F6-02: missing clippy in components
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace('      "clippy"\n', "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T2-F6-02")

        # T2-F6-03: missing libpulseaudio in linuxRuntimeLibs
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace("libpulseaudio", "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T2-F6-03")

        # T2-F6-04: enterTest missing nasm
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace("    nasm --version\n", "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T2-F6-04")

        # T2-F6-05: broken devenv.yaml / devenv.lock input mismatch
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "devenv.yaml").write_text(COMPLIANT_DEVENV_YAML + "  missing-input:\n    url: github:foo/bar\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F6-05")

        # T2-F7-02: missing default-features = false on rustls
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "Cargo.toml").read_text(encoding="utf-8").replace("default-features = false, ", "")
            (r / "Cargo.toml").write_text(ct, encoding="utf-8")
            self._assert_check_fails(r, "T2-F7-02")

        # T2-F7-04: /nix/store/ path in .cargo/config.toml
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / ".cargo" / "config.toml").write_text(
                '[target.x86_64-pc-windows-gnu]\nlinker = "/nix/store/1234-mingw/bin/x86_64-w64-mingw32-gcc"\nar = "x86_64-w64-mingw32-ar"\n',
                encoding="utf-8",
            )
            self._assert_check_fails(r, "T2-F7-04")

        # T2-F7-05: missing build-windows script
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace("build-windows.exec", "other.exec")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T2-F7-05")

        # T2-F8-01: job missing runs-on
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace("    runs-on: ubuntu-latest\n", "", 1)
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-01")

        # T2-F8-02: continue-on-error: true AND || true
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace(
                "      - name: Clippy\n",
                "      - name: Clippy\n        continue-on-error: true\n",
            )
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-02")

        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace(
                "cargo test --workspace",
                "cargo test --workspace || true",
            )
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-02")

        # T2-F8-03: Windows cross job missing nasm / AWS_LC_SYS_PREBUILT_NASM
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
            ci = ci.replace('      AWS_LC_SYS_PREBUILT_NASM: "1"\n', "").replace("gcc-mingw-w64-x86-64 nasm", "gcc-mingw-w64-x86-64")
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-03")

        # T2-F8-04: -A warnings / missing -D warnings
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace("-D warnings", "-A warnings")
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-04")

        # T2-F8-05: cargo test omitting --workspace
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace("cargo test --workspace", "cargo test")
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-05")

    def test_08_tier3_and_tier4_mutations(self) -> None:
        # T3-01: sibling crate violation
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-audio" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-audio" / "Cargo.toml").write_text(ct + "emumble-mumble.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T3-01")

        # T3-08: duplicate conflicting FFMPEG_DIR in devenv.nix env
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace(
                '    FFMPEG_DIR = "/opt/ffmpeg-mingw";',
                '    FFMPEG_DIR = "/opt/ffmpeg-mingw";\n    FFMPEG_DIR = "/opt/other";',
            )
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T3-08")

        # T3-09: misaligned .cargo/config.toml & ci.yml
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / ".cargo" / "config.toml").write_text(
                '[target.x86_64-pc-windows-gnu]\nlinker = "/nix/store/bad/gcc"\nar = "x86_64-w64-mingw32-ar"\n',
                encoding="utf-8",
            )
            self._assert_check_fails(r, "T3-09")

        # T4-10: non-zero exit on --help causes FAIL + transparent non-short-circuiting details
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            main_rs = r / "crates" / "emumble-app" / "src" / "main.rs"
            main_rs.write_text(
                main_rs.read_text(encoding="utf-8").replace(
                    'eprintln!("usage: emumble [OPTIONS]");\n                process::exit(0);',
                    'eprintln!("usage failed");\n                process::exit(2);',
                ),
                encoding="utf-8",
            )
            res = get_check_map()["T4-10"][1](self._ctx(r))
            self.assertEqual(res.status, "FAIL")
            self.assertIn("emumble-help", res.details)
            self.assertIn("emumble-tree", res.details)
            self.assertIn("emumble-snap", res.details)

        # T4-10: missing ci.yml still runs cargo checks/binary smoke without short-circuiting
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / ".github" / "workflows" / "ci.yml").unlink()
            res = get_check_map()["T4-10"][1](self._ctx(r))
            self.assertEqual(res.status, "FAIL")
            self.assertIn("T3-09", res.details)
            self.assertIn("emumble-build", res.details)

    def test_09_run_e2e_cli_and_strict_env(self) -> None:
        runner = E2E_DIR / "run_e2e.sh"

        # --help -> exit 0
        h = subprocess.run([str(runner), "--help"], capture_output=True, text=True, check=False)
        self.assertEqual(h.returncode, 0, h.stderr)
        self.assertIn("--structural-only", h.stdout)

        # --list -> exit 0 and lists all 49 checks
        lst = subprocess.run([str(runner), "--list"], capture_output=True, text=True, check=False)
        self.assertEqual(lst.returncode, 0, lst.stderr)
        for cid in get_registered_ids():
            self.assertIn(cid, lst.stdout)

        # unknown flag -> exit 2
        bad = subprocess.run([str(runner), "--bogus-flag"], capture_output=True, text=True, check=False)
        self.assertEqual(bad.returncode, 2)

        # --structural-only on compliant fixture with E2E_STRICT_ENV=0 -> exit 0
        env_ok = dict(self._base_env)
        env_ok["EMUMBLE_REPO_ROOT"] = str(self._compliant_repo)
        env_ok["E2E_STRICT_ENV"] = "0"
        st = subprocess.run([str(runner), "--structural-only"], env=env_ok, capture_output=True, text=True, check=False)
        self.assertEqual(st.returncode, 0, st.stdout + "\n" + st.stderr)
        for cid in get_registered_ids():
            self.assertIn(f"[PASS] {cid} ", st.stdout)
        env_pass = sum(
            1
            for tag in ("ENV-MINGW", "ENV-NIX", "ENV-SHELLCHECK", "ENV-YAMLLINT")
            if f"[PASS] {tag}:" in st.stdout
        )
        self.assertIn(f"SUMMARY: PASS={49 + env_pass} FAIL=0", st.stdout)

        # --tier 1 WITHOUT --structural-only on compliant fixture executes e2e_t1_smoke and passes
        env_t1 = dict(env_ok)
        t1 = subprocess.run([str(runner), "--tier", "1"], env=env_t1, capture_output=True, text=True, check=False)
        self.assertEqual(t1.returncode, 0, t1.stdout + "\n" + t1.stderr)
        self.assertIn("[PASS] RUST-E2E-T1:", t1.stdout)

        # Missing e2e_tests/Cargo.toml WITHOUT --structural-only MUST explicitly FAIL
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "e2e_tests" / "Cargo.toml").unlink()
            env_miss = dict(self._base_env)
            env_miss["EMUMBLE_REPO_ROOT"] = str(r)
            env_miss["E2E_STRICT_ENV"] = "0"
            res_miss = subprocess.run([str(runner), "--tier", "2"], env=env_miss, capture_output=True, text=True, check=False)
            self.assertNotEqual(res_miss.returncode, 0)
            self.assertIn("[FAIL] RUST-E2E-T2:", res_miss.stdout)

        # Vacuous filter (0 matching e2e_t2_ tests) MUST FAIL
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "e2e_tests" / "tests" / "smoke.rs").write_text("#[test]\nfn unrelated_name() {}\n", encoding="utf-8")
            env_vac = dict(self._base_env)
            env_vac["EMUMBLE_REPO_ROOT"] = str(r)
            env_vac["E2E_STRICT_ENV"] = "0"
            res_vac = subprocess.run([str(runner), "--tier", "2"], env=env_vac, capture_output=True, text=True, check=False)
            self.assertNotEqual(res_vac.returncode, 0)
            self.assertIn("0 Rust tests passed", res_vac.stdout)

        # E2E_STRICT_ENV=1 promotes skipped ENV-* probe on PATH missing external tools to FAIL
        minimal_bin = Path(self._tmpdir.name) / "minimal_bin"
        minimal_bin.mkdir(exist_ok=True)
        for tool in ("bash", "python3", "cargo", "rustc", "rustfmt", "grep", "cat", "rm", "mkdir", "mktemp", "dirname", "pwd", "uname"):
            found = shutil.which(tool)
            if found:
                dst = minimal_bin / tool
                if not dst.exists():
                    dst.symlink_to(found)
        env_strict = dict(self._base_env)
        env_strict["EMUMBLE_REPO_ROOT"] = str(self._compliant_repo)
        env_strict["E2E_STRICT_ENV"] = "1"
        env_strict["PATH"] = str(minimal_bin)
        res_strict = subprocess.run(
            [str(runner), "--tier", "2", "--structural-only"],
            env=env_strict,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertNotEqual(res_strict.returncode, 0)
        self.assertIn("[strict-env]", res_strict.stdout)


class RegressionFixesTestSuite(unittest.TestCase):
    """Regression coverage for Secondary #1-#3, Challenger Parsers D1-D11, and Challenger Harness D1-D6."""

    def _no_ruby_path(self, tmp: Path) -> str:
        bin_dir = tmp / "no_ruby_bin"
        bin_dir.mkdir(exist_ok=True)
        for tool in ("bash", "cat", "dirname", "grep", "mktemp", "pwd", "python3", "rm", "uname"):
            found = shutil.which(tool)
            if found:
                dst = bin_dir / tool
                if not dst.exists():
                    dst.symlink_to(found)
        return str(bin_dir)

    def _write_minimal_static_repo(self, repo: Path) -> None:
        _write_compliant_repo(repo)

    def test_secondary_1_2_lowercase_x11_and_let_mingw_prefix(self) -> None:
        from checks import tier1_structural, tier2_structural, tier3_structural
        from checks.common import expand_nix_expr_tokens, parse_nix_file

        modern_nix = (
            COMPLIANT_DEVENV_NIX
            .replace(
                "  # Runtime libraries loaded via dlopen\n",
                "  mingwPkgs = pkgs.pkgsCross.mingw-msvcrt-x86_64;\n  # Runtime libraries loaded via dlopen\n",
            )
            .replace("xorg.libX11", "libx11")
            .replace("xorg.libXext", "libxext")
            .replace("xorg.libXfixes", "libxfixes")
            .replace("xorg.libXrandr", "libxrandr")
            .replace("xorg.libXcomposite", "libxcomposite")
            .replace("xorg.libXcursor", "libxcursor")
            .replace("xorg.libXi", "libxi")
            .replace("xorg.libxcb", "libxcb")
            .replace("pkgsCross.mingwW64.stdenv.cc", "mingwPkgs.stdenv.cc")
            .replace("pkgs.pkgsCross.mingwW64.stdenv.cc", "mingwPkgs.stdenv.cc")
        )
        summary = parse_nix_file(modern_nix)
        expanded = expand_nix_expr_tokens(summary.top_attrs[("packages",)], summary.let_bindings)
        joined_tokens = " ".join(t.value for t in expanded)
        self.assertIn("mingw-msvcrt-x86_64", joined_tokens)

        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            self._write_minimal_static_repo(repo)
            (repo / "devenv.nix").write_text(modern_nix, encoding="utf-8")
            ctx = CheckContext(repo_root=repo)
            self.assertEqual(tier1_structural.check_t1_f6_03(ctx).status, "PASS")
            self.assertEqual(tier2_structural.check_t2_f6_03(ctx).status, "PASS")
            self.assertEqual(tier1_structural.check_t1_f7_02(ctx).status, "PASS")
            self.assertEqual(tier2_structural.check_t2_f6_01(ctx).status, "PASS")
            # Direct static sub-check of T3-08 ingredients (no Cargo invocation)
            self.assertEqual(summary.duplicate_keys, [])
            self.assertEqual(tier1_structural.check_t1_f7_03(ctx).status, "PASS")

        # Repeated let-bound prefix in same list must expand BOTH occurrences
        dup_use_nix = """{ pkgs }:
let
  mingwPkgs = pkgs.pkgsCross.mingw-msvcrt-x86_64;
in {
  packages = [ mingwPkgs.foo mingwPkgs.stdenv.cc ];
}
"""
        s2 = parse_nix_file(dup_use_nix)
        e2 = [t.value for t in expand_nix_expr_tokens(s2.top_attrs[("packages",)], s2.let_bindings)]
        self.assertEqual(e2.count("mingw-msvcrt-x86_64"), 2)
        self.assertIn("cc", e2)
        # Keep reference check quiet
        _ = tier3_structural

    def test_parsers_d1_rust_escaped_single_quote_char_literals(self) -> None:
        from checks.common import find_ungated_unsafe_and_extern, strip_rust_comments_and_strings
        from checks import tier2_structural

        samples = [
            "fn f(c: char) -> bool { matches!(c, '\\''|'\"') }\npub fn bad() { unsafe { boom(); } todo!(); std::env::set_var(\"A\", \"B\"); }",
            "let a = ['\\'','\"']; unsafe { boom(); } todo!(); std::env::set_var(\"A\", \"B\");",
            "let a = (b'\\'','\"'); unsafe { boom(); } todo!();",
        ]
        for src in samples:
            cleaned = strip_rust_comments_and_strings(src)
            issues, _ = find_ungated_unsafe_and_extern(cleaned)
            self.assertTrue(issues, f"Expected unsafe finding for: {src!r}\ncleaned={cleaned!r}")
            self.assertIn("todo!()", cleaned)

        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            self._write_minimal_static_repo(repo)
            lib = repo / "crates" / "emumble-core" / "src" / "lib.rs"
            lib.write_text(samples[0] + "\n", encoding="utf-8")
            self.assertEqual(tier2_structural.check_t2_f1_03(CheckContext(repo_root=repo)).status, "FAIL")
            vdo_lib = repo / "crates" / "emumble-vdo" / "src" / "lib.rs"
            vdo_lib.write_text(samples[1] + "\n", encoding="utf-8")
            self.assertEqual(tier2_structural.check_t2_f3_01(CheckContext(repo_root=repo)).status, "FAIL")

    def test_parsers_d2_t2_f1_03_use_aliases_and_globs(self) -> None:
        from checks import tier2_structural

        bad_snippets = [
            'use std::env as e;\npub fn f() { unsafe { e::set_var("A", "B"); } }\n',
            'use std::env::{self as e};\npub fn f() { unsafe { e::remove_var("A"); } }\n',
            'use std::{fs, env as e};\npub fn f() { unsafe { e::set_var("A", "B"); } }\n',
            'use std::{env::{self, set_var}};\npub fn f() {}\n',
            'use std::env::*;\npub fn f() { unsafe { set_var("A", "B"); } }\n',
            'use std::env::*;\npub fn f() { unsafe { remove_var("A"); } }\n',
        ]
        for idx, code in enumerate(bad_snippets):
            with tempfile.TemporaryDirectory() as tmp:
                repo = Path(tmp) / "repo"
                self._write_minimal_static_repo(repo)
                (repo / "crates" / "emumble-core" / "src" / "lib.rs").write_text(code, encoding="utf-8")
                res = tier2_structural.check_t2_f1_03(CheckContext(repo_root=repo))
                self.assertEqual(res.status, "FAIL", f"snippet {idx} bypassed T2-F1-03: {code!r}")

        # Unused underscore discard should pass
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            self._write_minimal_static_repo(repo)
            (repo / "crates" / "emumble-core" / "src" / "lib.rs").write_text(
                "use std::env::{self, set_var as _};\npub fn ok() {}\n",
                encoding="utf-8",
            )
            self.assertEqual(tier2_structural.check_t2_f1_03(CheckContext(repo_root=repo)).status, "PASS")

    def test_parsers_d3_cfg_predicates_stacked_attrs_and_mod_paths(self) -> None:
        from checks.common import (
            find_ungated_unsafe_and_extern,
            is_module_gated_by_parent,
            module_prefix_for_file,
            strip_rust_cfg_test_blocks,
            strip_rust_comments_and_strings,
        )
        from checks import tier2_structural

        # D3a: any(test, ...) and #![cfg(any(test, feature = "default"))] must NOT be stripped
        c1, _, wt1 = strip_rust_cfg_test_blocks(
            strip_rust_comments_and_strings('#[cfg(any(test, target_os = "linux"))]\npub fn prod() { todo!(); }\n')
        )
        self.assertFalse(wt1)
        self.assertIn("todo!()", c1)

        _, _, wt2 = strip_rust_cfg_test_blocks(
            strip_rust_comments_and_strings('#![cfg(any(test, feature = "default"))]\npub fn prod() { todo!(); }\n')
        )
        self.assertFalse(wt2)

        c3, _, _ = strip_rust_cfg_test_blocks(
            strip_rust_comments_and_strings('#[cfg(not(all(not(test), windows)))]\npub fn prod() { todo!(); }\n')
        )
        self.assertIn("todo!()", c3)

        c4, _, _ = strip_rust_cfg_test_blocks(
            strip_rust_comments_and_strings('#[cfg(not(not(test)))]\nfn only_test() { todo!(); }\n')
        )
        self.assertNotIn("todo!()", c4)

        # D3b: target_os tautologies and bogus OS names must NOT gate unsafe
        for bad_cfg in (
            '#[cfg(any(target_os = "linux", not(target_os = "linux")))]\nunsafe extern "C" { fn always(); }\n',
            '#[cfg(not(target_os = "no_such_os"))]\nunsafe { always(); }\n',
            '#[cfg(target_os = "no_such_os")]\nunsafe { never(); }\n',
            '#[cfg(any(target_os = "linux", feature = "default"))]\nunsafe { leaky(); }\n',
        ):
            issues, _ = find_ungated_unsafe_and_extern(strip_rust_comments_and_strings(bad_cfg))
            self.assertTrue(issues, f"Expected ungated unsafe/extern for {bad_cfg!r}")

        for good_cfg in (
            '#[cfg(target_os = "linux")]\nunsafe { ok(); }\n',
            '#[cfg(all(unix, not(target_os = "windows")))]\nunsafe { ok(); }\n',
        ):
            issues, _ = find_ungated_unsafe_and_extern(strip_rust_comments_and_strings(good_cfg))
            self.assertEqual(issues, [], f"Expected gated unsafe for {good_cfg!r}")

        # D3c: stacked #[cfg(target_os = "linux")] + #[cfg(test)] must NOT dangle target_os onto next item
        stacked = (
            '#[cfg(target_os = "linux")]\n'
            '#[cfg(test)]\n'
            'fn t() {}\n'
            'pub fn bad() { unsafe { boom(); } }\n'
        )
        no_test, _, _ = strip_rust_cfg_test_blocks(strip_rust_comments_and_strings(stacked))
        issues, _ = find_ungated_unsafe_and_extern(no_test)
        self.assertEqual(len(issues), 1)
        self.assertEqual(issues[0][0], 4)

        # D3d: path-qualified module gating (and Rust 2018+ parent <mod>.rs)
        self.assertFalse(is_module_gated_by_parent(("helpers.rs",), {"sub/helpers"}))
        self.assertTrue(is_module_gated_by_parent(("sub", "sub_tests.rs"), {"sub/sub_tests"}))
        self.assertEqual(module_prefix_for_file(("platform.rs",)), "platform")
        self.assertTrue(is_module_gated_by_parent(("platform", "linux_impl.rs"), {"platform/linux_impl"}))

        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            self._write_minimal_static_repo(repo)
            sub = repo / "crates" / "emumble-vdo" / "src" / "sub"
            sub.mkdir(parents=True)
            (repo / "crates" / "emumble-vdo" / "src" / "lib.rs").write_text("pub mod sub;\n", encoding="utf-8")
            (sub / "mod.rs").write_text("#[cfg(test)]\nmod helpers;\n#[cfg(test)]\nmod sub_tests;\n", encoding="utf-8")
            (sub / "sub_tests.rs").write_text("pub fn t() { todo!(); }\n", encoding="utf-8")
            (sub / "helpers.rs").write_text("pub fn h() { todo!(); }\n", encoding="utf-8")
            # Root helpers.rs is NOT test-gated!
            (repo / "crates" / "emumble-vdo" / "src" / "helpers.rs").write_text("pub fn prod() { todo!(); }\n", encoding="utf-8")
            res = tier2_structural.check_t2_f3_01(CheckContext(repo_root=repo))
            self.assertEqual(res.status, "FAIL")
            self.assertIn("helpers.rs", res.details)
            self.assertNotIn("sub_tests.rs", res.details)

    def test_parsers_d4_d5_d6_nix_lexer_inherit_dups_and_decoys(self) -> None:
        from checks.common import NixSyntaxError, lex_nix, parse_nix_file
        from checks import tier1_structural, tier2_structural, tier3_structural

        # D4: ''\ escapes
        toks_nl = lex_nix("''line1''\\nline2''")
        self.assertEqual([t.value for t in toks_nl if t.kind == "STR"], ["line1\nline2"])
        toks_esc = lex_nix("''echo ''\\${FOO:-bar}''")
        self.assertEqual([t.kind for t in toks_esc], ["STR"])
        toks_q = lex_nix("''echo ''\\'' \"hi''")
        self.assertEqual([t.kind for t in toks_q], ["STR"])

        # D5a: split duplicate detection across env.FOO and env = { FOO = ...; }
        for bad_dup in (
            '{ pkgs }: { env.FFMPEG_DIR = "a"; env = { FFMPEG_DIR = "b"; }; }',
            '{ pkgs }: { env = { FFMPEG_DIR = "b"; }; env.FFMPEG_DIR = "a"; }',
            '{ pkgs }: { env.A.B = "1"; env.A = { B = "2"; }; }',
        ):
            s = parse_nix_file(bad_dup)
            self.assertTrue(s.duplicate_keys, f"Expected duplicate_keys for {bad_dup!r}")

        # D5b: inherit (pkgs) FOO BAR; must NOT skip FOO
        s_inh = parse_nix_file("{ pkgs }: { env = { inherit (pkgs) LIBCLANG_PATH LD_LIBRARY_PATH; }; }")
        self.assertIn(("env", "LIBCLANG_PATH"), s_inh.top_attrs)
        self.assertIn(("env", "LD_LIBRARY_PATH"), s_inh.top_attrs)

        # D5c: malformed missing ';' and empty RHS rejected
        for bad_syn in (
            "{ pkgs }: { packages = [ pkgs.nasm ]; a = 1 b = 2; }",
            "{ pkgs }: { a = ; }",
        ):
            with self.assertRaises(NixSyntaxError):
                parse_nix_file(bad_syn)

        # D6: string decoys rejected, shell comments ignored, env = rec/let..in supported
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            self._write_minimal_static_repo(repo)
            (repo / "devenv.nix").write_text(
                '{ pkgs }: { packages = with pkgs; [ "ffmpeg.dev" \'\'libpulseaudio\'\' ]; '
                "enterShell = ''\n  # FFMPEG_DIR is NOT set\n  # PKG_CONFIG_ALLOW_CROSS is NOT set\n''; "
                "enterTest = ''\n  # TODO: rustc pkg-config x86_64-w64-mingw32-gcc protoc nasm\n''; }\n",
                encoding="utf-8",
            )
            ctx = CheckContext(repo_root=repo)
            self.assertEqual(tier1_structural.check_t1_f6_01(ctx).status, "FAIL")
            self.assertEqual(tier1_structural.check_t1_f6_02(ctx).status, "FAIL")
            self.assertEqual(tier1_structural.check_t1_f7_03(ctx).status, "FAIL")
            self.assertEqual(tier2_structural.check_t2_f6_04(ctx).status, "FAIL")

            # rec { ... } and let ... in { ... } for env
            for env_block in (
                COMPLIANT_DEVENV_NIX.replace("  env = {", "  env = rec {"),
                COMPLIANT_DEVENV_NIX.replace("  env = {", '  env = let ff = "/opt/ffmpeg-mingw"; in {').replace(
                    'FFMPEG_DIR = "/opt/ffmpeg-mingw";', "FFMPEG_DIR = ff;"
                ),
            ):
                (repo / "devenv.nix").write_text(env_block, encoding="utf-8")
                self.assertEqual(tier1_structural.check_t1_f6_04(ctx).status, "PASS")
                self.assertEqual(tier2_structural.check_t2_f6_03(ctx).status, "PASS")
                self.assertEqual(tier1_structural.check_t1_f7_02(ctx).status, "PASS")
                self.assertEqual(tier1_structural.check_t1_f7_03(ctx).status, "PASS")
                self.assertEqual(tier3_structural.check_t3_08(ctx).status, "PASS")

    def test_parsers_d7_d8_d9_d10_d11_yaml_and_ci_checks(self) -> None:
        from checks.common import YamlParseError, parse_yaml_subset
        from checks import tier1_structural, tier2_structural

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            no_ruby = self._no_ruby_path(tmp_path)
            repo = tmp_path / "repo"
            self._write_minimal_static_repo(repo)
            ci_file = repo / ".github" / "workflows" / "ci.yml"
            ctx = CheckContext(repo_root=repo, env={"PATH": no_ruby})

            # D11: adjacent quoted YAML scalars rejected without ruby
            for bad_yaml in ('name: "foo" "bar"\n', "name: 'foo' 'bar'\n"):
                with self.assertRaises(YamlParseError):
                    parse_yaml_subset(bad_yaml)
                ci_file.write_text(bad_yaml + COMPLIANT_CI_YML.split("\n", 1)[1], encoding="utf-8")
                self.assertEqual(tier1_structural.check_t1_f8_01(ctx).status, "FAIL")
                self.assertEqual(tier2_structural.check_t2_f8_01(ctx).status, "FAIL")

            # D7: ubuntu-latest running only --target=x86_64-pc-windows-gnu has NO Linux job
            ci_file.write_text(
                "name: CI\non: [push, pull_request]\njobs:\n  win:\n    runs-on: ubuntu-latest\n"
                "    steps:\n      - run: cargo check --workspace --target=x86_64-pc-windows-gnu\n",
                encoding="utf-8",
            )
            self.assertEqual(tier1_structural.check_t1_f8_04(ctx).status, "FAIL")

            # D8: continue-on-error: ${{ true }}, || exit 0, ; exit 0, || : # ignore, || echo, set +e
            for bad_clause in (
                ("        continue-on-error: ${{ true }}\n", True),
                ("cargo test --workspace || exit 0", False),
                ("cargo test --workspace; exit 0", False),
                ("cargo test --workspace || : # ignore", False),
                ('cargo test --workspace || echo "ignored"', False),
                ("set +e\n          cargo test --workspace", False),
            ):
                if bad_clause[1]:
                    txt = COMPLIANT_CI_YML.replace("      - name: Clippy\n", "      - name: Clippy\n" + bad_clause[0])
                else:
                    txt = COMPLIANT_CI_YML.replace("cargo test --workspace", bad_clause[0])
                ci_file.write_text(txt, encoding="utf-8")
                self.assertEqual(tier2_structural.check_t2_f8_02(ctx).status, "FAIL", f"bypass: {bad_clause[0]!r}")

            # D8 comment should NOT false-fail
            ci_file.write_text(COMPLIANT_CI_YML + "\n      # never do cargo test --workspace || true\n", encoding="utf-8")
            self.assertEqual(tier2_structural.check_t2_f8_02(ctx).status, "PASS")

            # Secondary #3 & D9: YAML comments ignored, --allow=warnings/--allow warnings/RUSTFLAGS="" caught
            ci_file.write_text("# Never pass -A warnings or --cap-lints=allow\n" + COMPLIANT_CI_YML, encoding="utf-8")
            self.assertEqual(tier2_structural.check_t2_f8_04(ctx).status, "PASS")

            for bad_f8_04 in (
                COMPLIANT_CI_YML.replace("-D warnings", "--allow=warnings"),
                COMPLIANT_CI_YML.replace("-D warnings", "--allow warnings"),
                "env:\n  RUSTFLAGS: \"-D warnings\"\n" + COMPLIANT_CI_YML.replace(
                    "cargo clippy --workspace --all-targets -- -D warnings",
                    'RUSTFLAGS="" cargo clippy --workspace --all-targets',
                ),
            ):
                ci_file.write_text(bad_f8_04, encoding="utf-8")
                self.assertEqual(tier2_structural.check_t2_f8_04(ctx).status, "FAIL")

            # D10: echo spoofing, # nasm comment, e2e skip bypass, --exclude, working-directory, e2e clippy
            ci_file.write_text(
                COMPLIANT_CI_YML.replace("cargo test --workspace", 'echo "cargo test --workspace"'),
                encoding="utf-8",
            )
            self.assertEqual(tier1_structural.check_t1_f8_03(ctx).status, "FAIL")
            self.assertEqual(tier2_structural.check_t2_f8_05(ctx).status, "FAIL")

            ci_file.write_text(
                COMPLIANT_CI_YML
                .replace('      AWS_LC_SYS_PREBUILT_NASM: "1"\n', "")
                .replace("gcc-mingw-w64-x86-64 nasm", "gcc-mingw-w64-x86-64\n          # nasm not installed"),
                encoding="utf-8",
            )
            self.assertEqual(tier2_structural.check_t2_f8_03(ctx).status, "FAIL")

            for bad_f8_05 in (
                COMPLIANT_CI_YML + "      - run: cargo test -p emumble-core -- --skip e2e_tests\n",
                COMPLIANT_CI_YML.replace("cargo test --workspace", "cargo test --workspace --exclude emumble-app"),
                COMPLIANT_CI_YML.replace(
                    "      - name: Workspace tests\n        run: cargo test --workspace",
                    "      - name: Workspace tests\n        working-directory: crates/emumble-app\n        run: cargo test --workspace",
                ),
            ):
                ci_file.write_text(bad_f8_05, encoding="utf-8")
                self.assertEqual(tier2_structural.check_t2_f8_05(ctx).status, "FAIL")

            ci_file.write_text(
                COMPLIANT_CI_YML.replace(
                    "      - name: Workspace tests\n",
                    "      - name: E2E clippy\n        run: cargo clippy --manifest-path e2e_tests/Cargo.toml --all-targets -- -D warnings\n      - name: Workspace tests\n",
                ),
                encoding="utf-8",
            )
            self.assertEqual(tier2_structural.check_t2_f8_05(ctx).status, "PASS")

    def test_harness_d1_d2_d3_d4_d5_d6(self) -> None:
        from checks.common import run_cmd
        from checks import tier1_structural, tier2_structural, tier4_structural

        runner = E2E_DIR / "run_e2e.sh"

        # D5: run_cmd replaces invalid UTF-8 without raising UnicodeDecodeError
        with tempfile.TemporaryDirectory() as tmp:
            res = run_cmd(
                [sys.executable, "-c", "import sys; sys.stdout.buffer.write(b'\\xff\\xfeok\\n')"],
                cwd=Path(tmp),
                timeout=5.0,
            )
            self.assertEqual(res.returncode, 0)
            self.assertIn("ok", res.stdout)

        # D2 & D3 & D4 on run_e2e.sh
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            cargo_home = _build_vendor_and_cargo_home(tmp_path)
            repo = tmp_path / "repo"
            _write_compliant_repo(repo)
            env_base = dict(os.environ)
            env_base["CARGO_HOME"] = str(cargo_home)
            env_base["EMUMBLE_REPO_ROOT"] = str(repo)
            _generate_lockfile_with_pinned_rune(repo, env_base)

            # D2: build.rs cargo:warning=test result: ok. 1 passed; spoof must FAIL
            (repo / "e2e_tests" / "build.rs").write_text(
                'fn main() { println!("cargo:warning=test result: ok. 1 passed; 0 failed;"); }\n',
                encoding="utf-8",
            )
            (repo / "e2e_tests" / "tests" / "smoke.rs").write_text("#[test]\nfn unrelated() {}\n", encoding="utf-8")
            d2 = subprocess.run([str(runner), "--tier", "1"], env=env_base, capture_output=True, text=True, check=False)
            self.assertNotEqual(d2.returncode, 0)
            self.assertIn("0 Rust tests passed", d2.stdout)

            # D3: fake failing devenv with missing devenv.nix (no nix-instantiate) must FAIL ENV-NIX
            fake_bin = tmp_path / "fake_devenv_bin"
            fake_bin.mkdir()
            for tool in ("bash", "python3", "cargo", "rustc", "rustfmt", "grep", "cat", "rm", "mkdir", "mktemp", "dirname", "pwd", "uname", "head"):
                found = shutil.which(tool)
                if found:
                    (fake_bin / tool).symlink_to(found)
            fake_devenv = fake_bin / "devenv"
            fake_devenv.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
            fake_devenv.chmod(0o755)
            repo_no_nix = tmp_path / "repo_no_nix"
            shutil.copytree(repo, repo_no_nix)
            (repo_no_nix / "devenv.nix").unlink()
            env_d3 = dict(env_base)
            env_d3["EMUMBLE_REPO_ROOT"] = str(repo_no_nix)
            env_d3["PATH"] = str(fake_bin)
            d3 = subprocess.run([str(runner), "--tier", "2", "--structural-only"], env=env_d3, capture_output=True, text=True, check=False)
            self.assertIn("[FAIL] ENV-NIX:", d3.stdout)

            # D4: AWS_LC_SYS_PREBUILT_NASM=true enables ENV-MINGW without nasm on PATH
            mingw_bin = tmp_path / "mingw_bin"
            mingw_bin.mkdir()
            for tool in ("bash", "python3", "grep", "cat", "rm", "mkdir", "mktemp", "dirname", "pwd", "uname", "head"):
                found = shutil.which(tool)
                if found:
                    (mingw_bin / tool).symlink_to(found)
            for fake_name, body in (
                ("rustup", '#!/bin/sh\necho "x86_64-pc-windows-gnu"\n'),
                ("x86_64-w64-mingw32-gcc", "#!/bin/sh\nexit 0\n"),
                ("x86_64-w64-mingw32-ar", "#!/bin/sh\nexit 0\n"),
                ("cargo", "#!/bin/sh\nexit 0\n"),
            ):
                p = mingw_bin / fake_name
                p.write_text(body, encoding="utf-8")
                p.chmod(0o755)
            env_d4 = dict(env_base)
            env_d4["PATH"] = str(mingw_bin)
            env_d4["AWS_LC_SYS_PREBUILT_NASM"] = "true"
            d4 = subprocess.run([str(runner), "--tier", "2", "--structural-only"], env=env_d4, capture_output=True, text=True, check=False)
            self.assertIn("[PASS] ENV-MINGW:", d4.stdout)

            # D6: renamed rustls and renamed workspace ring caught by T2-F7-02, T2-F7-01, T1-F7-04
            repo_d6 = tmp_path / "repo_d6"
            shutil.copytree(repo, repo_d6)
            m_toml = repo_d6 / "crates" / "emumble-mumble" / "Cargo.toml"
            m_toml.write_text(
                m_toml.read_text(encoding="utf-8") + 'my_tls = { package = "rustls", version = "0.23", features = ["ring"] }\n',
                encoding="utf-8",
            )
            ctx_d6 = CheckContext(repo_root=repo_d6, env=env_base)
            self.assertEqual(tier2_structural.check_t2_f7_02(ctx_d6).status, "FAIL")
            self.assertEqual(tier2_structural.check_t2_f7_01(ctx_d6).status, "FAIL")
            self.assertEqual(tier1_structural.check_t1_f7_04(ctx_d6).status, "FAIL")

            repo_d6_ring = tmp_path / "repo_d6_ring"
            shutil.copytree(repo, repo_d6_ring)
            root_ct = repo_d6_ring / "Cargo.toml"
            root_ct.write_text(
                root_ct.read_text(encoding="utf-8") + 'my_crypto = { package = "ring", version = "0.17" }\n',
                encoding="utf-8",
            )
            self.assertEqual(tier2_structural.check_t2_f7_01(CheckContext(repo_root=repo_d6_ring, env=env_base)).status, "FAIL")

            # D1 & D5 on T4-10: SIGABRT/signal kill and invalid UTF-8 tree.json/--help must FAIL without crashing
            repo_t4 = tmp_path / "repo_t4"
            shutil.copytree(repo, repo_t4)
            (repo_t4 / "crates" / "emumble-app" / "src" / "main.rs").write_text(
                COMPLIANT_APP_MAIN_RS
                .replace('process::exit(1);', 'process::abort();')
                .replace(
                    'let _ = fs::write(&path, r#"{"elements":[],"accessibility":[]}"#);',
                    'let _ = fs::write(&path, b"\\xff\\xfe{bad");',
                ),
                encoding="utf-8",
            )
            res_t4 = tier4_structural.check_t4_10(CheckContext(repo_root=repo_t4, env=env_base))
            self.assertEqual(res_t4.status, "FAIL")
            self.assertIn("emumble-tree", res_t4.details)
            self.assertIn("emumble-no-display", res_t4.details)


if __name__ == "__main__":
    unittest.main()
