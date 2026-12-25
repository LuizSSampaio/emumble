"""Compliant fixture templates for self-check suites."""

from __future__ import annotations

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
