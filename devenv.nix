{
  pkgs,
  lib,
  config,
  inputs,
  ...
}:

let
  # Runtime libraries loaded via dlopen by rune-window, wgpu, and audio backends on Linux
  linuxRuntimeLibs = with pkgs; [
    vulkan-loader
    libGL
    wayland
    libxkbcommon
    xorg.libX11
    xorg.libXcursor
    xorg.libXrandr
    xorg.libXi
    xorg.libxcb
    alsa-lib
    libpulseaudio
    fontconfig
    freetype
  ];
in
{
  # Rust toolchain with Linux and Windows (MinGW) targets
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
      "rust-analyzer"
      "rust-src"
    ];
  };

  packages = with pkgs; [
    git
    pkg-config
    cmake
    protobuf

    # C/C++ & bindgen support
    llvmPackages.clang

    # Linux audio & codec dependencies (cpal, opus, tls)
    alsa-lib
    libopus
    openssl
    fontconfig
    freetype

    # Linux GPU & windowing libraries (rune / wgpu / wayland / x11)
    vulkan-loader
    libGL
    wayland
    libxkbcommon
    xorg.libX11
    xorg.libXcursor
    xorg.libXrandr
    xorg.libXi
    xorg.libxcb

    # Windows cross-compilation toolchain (MinGW-w64)
    pkgsCross.mingwW64.stdenv.cc
  ];

  env = {
    # Expose dlopen'd GPU, Wayland/X11, and audio libraries on Linux
    LD_LIBRARY_PATH = lib.makeLibraryPath linuxRuntimeLibs;

    # Bindgen support
    LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";

    # Windows (x86_64-pc-windows-gnu) cross-compilation toolchain for Cargo & cc-rs
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "${pkgs.pkgsCross.mingwW64.stdenv.cc}/bin/x86_64-w64-mingw32-gcc";
    CC_x86_64_pc_windows_gnu = "${pkgs.pkgsCross.mingwW64.stdenv.cc}/bin/x86_64-w64-mingw32-gcc";
    CXX_x86_64_pc_windows_gnu = "${pkgs.pkgsCross.mingwW64.stdenv.cc}/bin/x86_64-w64-mingw32-g++";
    AR_x86_64_pc_windows_gnu = "${pkgs.pkgsCross.mingwW64.stdenv.cc.bintools.bintools_bin}/bin/x86_64-w64-mingw32-ar";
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

  enterShell = ''
    echo "emumble devenv ready (Rust $(rustc --version | cut -d' ' -f2), targets: linux + windows-gnu)"
  '';

  enterTest = ''
    echo "Verifying toolchain..."
    rustc --version
    cargo --version
    x86_64-w64-mingw32-gcc --version
    pkg-config --modversion opus alsa
    protoc --version
  '';
}
