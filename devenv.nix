{
  pkgs,
  lib,
  config,
  inputs,
  ...
}:

let
  # Canonical warning-free MinGW-w64 (MSVCRT ABI matching Rust's x86_64-pc-windows-gnu).
  # Replaces deprecated alias `pkgs.pkgsCross.mingwW64`.
  mingwPkgs = pkgs.pkgsCross.mingw-msvcrt-x86_64;

  # Runtime libraries loaded via dlopen by rune-window, rune-media-av, wgpu,
  # audio, capture, and media backends on Linux.
  # Note: lib.makeLibraryPath picks the `lib` output when present (ffmpeg, dbus, fontconfig)
  # and falls back to `out` otherwise.
  linuxRuntimeLibs = with pkgs; [
    # GPU / windowing / fonts
    vulkan-loader
    libGL
    wayland
    libxkbcommon
    fontconfig
    freetype

    # X11 / XShm / screen capture (canonical lowercase names; replace deprecated xorg.libX*)
    libx11
    libxext # provides XShm
    libxfixes
    libxcomposite
    libxdamage
    libxcursor
    libxrandr
    libxi
    libxcb

    # Audio, media & IPC
    alsa-lib
    libpulseaudio
    pipewire
    libopus
    ffmpeg
    dbus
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
    # Core build tools (nasm satisfies aws-lc-sys natively; AWS_LC_SYS_PREBUILT_NASM=1
    # is only a fallback on hosts without nasm on PATH)
    git
    python3
    pkg-config
    cmake
    nasm
    protobuf

    # C/C++ & bindgen support
    llvmPackages.clang

    # Linux audio, media, codec, IPC & TLS dependencies (bare packages so devenv links
    # bin/lib/dev/include into $DEVENV_PROFILE and mkShell's getDev feeds pkg-config)
    alsa-lib
    libpulseaudio
    pipewire
    libopus
    ffmpeg # unversioned ffmpeg is ffmpeg_9 (9.0.2); swap to ffmpeg_7/ffmpeg_8 if future ffmpeg-next needs an older major
    dbus
    openssl
    fontconfig
    freetype

    # Linux GPU, windowing & X11/XShm capture libraries (canonical lowercase attrs; replace xorg.libX*)
    vulkan-loader
    libGL
    wayland
    libxkbcommon
    libx11
    libxext # provides XShm
    libxfixes
    libxcomposite
    libxdamage
    libxcursor
    libxrandr
    libxi
    libxcb

    # Windows cross-compilation toolchain (MinGW-w64, MSVCRT ABI)
    # Note: pinned nixpkgs defaults MinGW GCC threads to `windows.mcfgthreads`, whereas
    # `aws-lc-sys 0.48.0` (`aws-lc/crypto/internal.h:37-42` + `builder/cc_builder.rs:298-304`)
    # includes `<sched.h>`/`<pthread.h>` and passes `-pthread` under MinGW GCC (`__MINGW32__ && !__clang__`).
    # winpthreads supplies those POSIX headers and `sched_yield`; cross-only flags below add it.
    mingwPkgs.stdenv.cc
  ];

  env = {
    # Expose dlopen'd GPU, Wayland/X11/XShm, audio, PipeWire, FFmpeg, and D-Bus libs on Linux.
    # PKG_CONFIG_PATH is intentionally NOT overridden here: devenv passes `packages` into
    # pkgs.mkShell (strictDeps unset), so pkg-config's setup hook automatically populates
    # PKG_CONFIG_PATH with every package's `dev` output and transitive propagatedBuildInputs
    # (both lib/pkgconfig and share/pkgconfig).
    LD_LIBRARY_PATH = lib.makeLibraryPath linuxRuntimeLibs;

    # Bindgen support
    LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";

    # Keep host Linux builds on the native compiler even though packages also includes
    # the MinGW cross compiler (whose setup hook exports unprefixed CC/CXX/AR).
    CC = "${pkgs.stdenv.cc}/bin/cc";
    CXX = "${pkgs.stdenv.cc}/bin/c++";
    AR = "${pkgs.stdenv.cc.bintools.bintools_bin}/bin/ar";

    # Windows (x86_64-pc-windows-gnu) cross-compilation toolchain for Cargo & cc-rs.
    # Do NOT set PKG_CONFIG_ALLOW_CROSS=1 globally (would leak Linux .pc files into MinGW).
    # Do NOT hardcode FFMPEG_DIR: pass your prebuilt BtbN/FFmpeg-Builds MinGW FFmpeg SDK
    # (win64-lgpl-shared / win64-gpl-shared) via `export FFMPEG_DIR=/path/to/ffmpeg-win64`.
    # AWS_LC_SYS_PREBUILT_NASM is also intentionally omitted because `pkgs.nasm` is on PATH.
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "${mingwPkgs.stdenv.cc}/bin/x86_64-w64-mingw32-gcc";
    CC_x86_64_pc_windows_gnu = "${mingwPkgs.stdenv.cc}/bin/x86_64-w64-mingw32-gcc";
    CXX_x86_64_pc_windows_gnu = "${mingwPkgs.stdenv.cc}/bin/x86_64-w64-mingw32-g++";
    AR_x86_64_pc_windows_gnu = "${mingwPkgs.stdenv.cc.bintools.bintools_bin}/bin/x86_64-w64-mingw32-ar";

    # MinGW GCC from nixpkgs uses mcfgthreads by default; provide winpthreads only to
    # x86_64-pc-windows-gnu C/C++ builds and the Rust linker so aws-lc-sys finds sched.h.
    CFLAGS_x86_64_pc_windows_gnu = "-I${mingwPkgs.windows.pthreads}/include";
    CXXFLAGS_x86_64_pc_windows_gnu = "-I${mingwPkgs.windows.pthreads}/include";
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = "-Lnative=${mingwPkgs.windows.pthreads}/lib -lpthread";

    # Nix's default MinGW GCC uses mcfgthreads and does not search the separate
    # Winpthreads package. Expose its DLL directory so Windows packaging bundles
    # libwinpthread-1.dll (imported by emumble.exe) beside the executable.
    # libtool's win32-dll support installs the DLL under `bin`, while `lib`
    # contains only the import/static libraries.
    MINGW_WINPTHREAD_DLL_DIR = "${mingwPkgs.windows.pthreads}/bin";
  };

  scripts = {
    check-linux.exec = ''
      cargo check --target x86_64-unknown-linux-gnu "$@"
    '';
    check-windows.exec = ''
      if [ -n "''${FFMPEG_DIR:-}" ]; then
        PKG_CONFIG_ALLOW_CROSS=1 \
        PKG_CONFIG_PATH_x86_64_pc_windows_gnu="''${FFMPEG_DIR}/lib/pkgconfig" \
        AWS_LC_SYS_USE_SYSTEM_x86_64_pc_windows_gnu=0 \
        LIBOPUS_NO_PKG=1 \
          cargo check --target x86_64-pc-windows-gnu "$@"
      else
        LIBOPUS_NO_PKG=1 \
          cargo check --target x86_64-pc-windows-gnu "$@"
      fi
    '';
    build-windows.exec = ''
      if [ -n "''${FFMPEG_DIR:-}" ]; then
        PKG_CONFIG_ALLOW_CROSS=1 \
        PKG_CONFIG_PATH_x86_64_pc_windows_gnu="''${FFMPEG_DIR}/lib/pkgconfig" \
        AWS_LC_SYS_USE_SYSTEM_x86_64_pc_windows_gnu=0 \
        LIBOPUS_NO_PKG=1 \
          cargo build --target x86_64-pc-windows-gnu "$@"
      else
        LIBOPUS_NO_PKG=1 \
          cargo build --target x86_64-pc-windows-gnu "$@"
      fi
    '';
  };

  enterShell = ''
    # The MinGW cross compiler's Nix setup hook exports unprefixed CC/CXX/AR.
    # Restore the native Linux toolchain for host builds; cross builds use the
    # explicit *_x86_64_pc_windows_gnu variables set above.
    export CC="${pkgs.stdenv.cc}/bin/cc"
    export CXX="${pkgs.stdenv.cc}/bin/c++"
    export AR="${pkgs.stdenv.cc.bintools.bintools_bin}/bin/ar"
    echo "emumble devenv ready (Rust $(rustc --version | cut -d' ' -f2), targets: linux + windows-gnu)"
    if [ -z "''${FFMPEG_DIR:-}" ]; then
      echo "Hint: set FFMPEG_DIR to a BtbN/FFmpeg-Builds MinGW FFmpeg SDK (win64-lgpl-shared / win64-gpl-shared) for future ffmpeg-sys-next Windows builds."
    fi
  '';

  # Note: devenv executes enterTest with `set -euo pipefail`.
  enterTest = ''
    echo "Verifying toolchain..."
    rustc --version
    cargo --version
    nasm --version
    cmake --version
    protoc --version
    x86_64-w64-mingw32-gcc --version
    x86_64-w64-mingw32-g++ --version
    x86_64-w64-mingw32-ar --version
    pkg-config --modversion \
      opus alsa \
      libavcodec libavformat libavutil libswscale libswresample \
      libpipewire-0.3 libpulse dbus-1 \
      x11 xext xfixes xcomposite xdamage xrandr xi xcursor xcb
  '';
}
