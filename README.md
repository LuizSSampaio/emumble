# emumble

A cross-platform native **Mumble** and **VDO.ninja** desktop client for **Linux** and **Windows**, written in Rust with the [`rune`](https://github.com/anomalyco/rune) UI framework.

> **Under Active Development:** `emumble` is early in development. Core Mumble networking, certificate security, encrypted voice transport, and persistent configuration are in place, while native audio/video backends, VDO.ninja streaming, and the full interactive UI are still being built.

## Features

### Available Today

- **Secure Mumble connections (TLS + TOFU)** — Connects over TLS using `rustls` (`aws-lc-rs`) with Trust-On-First-Use (TOFU) server certificate pinning, SHA-256 fingerprint inspection, and explicit mismatch warnings.
- **Client identity certificates** — Generates, loads, and manages self-signed `.pem` and `.p12` (PKCS#12) client certificates with optional passphrase unlock.
- **Server queries, state sync, and chat** — Supports UDP server ping queries, channel/user state synchronization, and sanitized HTML chat message parsing.
- **Encrypted voice transport** — Implements OCB2-AES128 UDP voice framing and an Opus codec pipeline with jitter buffering.
- **Atomic, versioned configuration** — Persists server bookmarks, trusted server certificates, client identity metadata, audio settings, per-user volume/mute overrides, VDO.ninja settings, and UI preferences as TOML with atomic writes and owner-only (`0600`) Unix permissions for sensitive files.
- **Opt-in updates on Linux and Windows** — Checks GitHub Releases for newer versions when enabled in the Settings → Updates tab, or manually on demand with one-click in-app replacement.
- **Responsive async architecture & logging** — Runs networking and backend tasks on a background `tokio` runtime bridged to the `rune` UI without blocking frames, with structured `tracing` logs.

### In Progress

- Native audio device capture and playback, push-to-talk (PTT), voice activity detection (VAD), and voice DSP (echo cancellation, noise suppression, and automatic gain control).
- Screen and window capture, system audio loopback, and FFmpeg-based video encoding/decoding.
- VDO.ninja signaling, WebRTC peer streaming, and in-channel stream discovery.
- Full interactive desktop interface (server browser, channel tree, chat composer, voice controls, and settings panels).

## Screenshots

*Screenshots and demo recordings will be added here once the full interactive desktop interface lands.*

## Getting Started

Prebuilt x64 packages and executables are attached to [GitHub Releases](https://github.com/LuizSSampaio/emumble/releases) whenever a `v*` tag is pushed: a raw Linux executable, AppImage, `.deb`, and `.rpm` for Linux, plus a Windows portable archive, NSIS installer, and raw executable. You can also build and run `emumble` from source.

### Prerequisites

- **Rust** stable toolchain (edition `2024`, via [`rustup`](https://rustup.rs/))
- **Git**

### Linux (Native)

On Debian/Ubuntu-based distributions, install the native toolchain and system libraries:

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  pkg-config \
  cmake \
  nasm \
  protobuf-compiler \
  libclang-dev \
  libopus-dev \
  libasound2-dev \
  libpipewire-0.3-dev \
  libpulse-dev \
  libavcodec-dev \
  libavformat-dev \
  libavutil-dev \
  libswscale-dev \
  libswresample-dev \
  libavdevice-dev \
  libavfilter-dev \
  libdbus-1-dev \
  libx11-dev \
  libxext-dev \
  libxfixes-dev \
  libxcomposite-dev \
  libxdamage-dev \
  libxrandr-dev \
  libxi-dev \
  libxcursor-dev \
  libxcb1-dev \
  libxkbcommon-dev \
  libxkbcommon-x11-dev \
  libfontconfig1-dev \
  libfreetype-dev \
  libwayland-dev \
  libssl-dev \
  libvulkan-dev
```

Clone the repository and run the client:

```bash
git clone https://github.com/LuizSSampaio/emumble.git
cd emumble
cargo run --release
```

To build only the binary (written to `target/release/emumble`):

```bash
cargo build --release
```

### Windows (Native)

1. Install the Rust stable toolchain (`x86_64-pc-windows-msvc`), [Visual Studio C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) (with the Windows SDK), and [CMake](https://cmake.org/download/).
2. Optionally install [NASM](https://www.nasm.us/). If NASM is not installed, set `AWS_LC_SYS_PREBUILT_NASM=1` so `aws-lc-sys` uses its bundled prebuilt objects.

Clone and run in PowerShell:

```powershell
git clone https://github.com/LuizSSampaio/emumble.git
cd emumble
$env:AWS_LC_SYS_PREBUILT_NASM = "1"
cargo run --release
```

### Nix / `devenv`

If you use [Nix](https://nixos.org/) and [`devenv`](https://devenv.sh/), the repository ships a `devenv.nix` configuration that provisions the Rust toolchain (Linux native + `x86_64-pc-windows-gnu` cross targets), required Linux development and runtime libraries, `LD_LIBRARY_PATH`, and helper commands (`check-linux`, `check-windows`, `build-windows`):

```bash
git clone https://github.com/LuizSSampaio/emumble.git
cd emumble
devenv shell
cargo run --release
```

### Logging Verbosity

`emumble` uses `tracing` with `RUST_LOG` filtering:

```bash
RUST_LOG=info cargo run --release
```

## FAQ / Troubleshooting

### Linux fails to load audio, display, or media libraries at runtime

The UI, rendering, audio, and capture stack loads several shared libraries dynamically (Vulkan, Wayland/X11, ALSA, PulseAudio, PipeWire, Opus, FFmpeg, and D-Bus). Make sure the packages listed in [Linux (Native)](#linux-native) are installed, or run inside `devenv shell`, which configures `LD_LIBRARY_PATH` automatically.

### Build fails in `aws-lc-sys` due to missing `nasm`

Install `nasm` via your system package manager, or set `AWS_LC_SYS_PREBUILT_NASM=1` in your environment so `aws-lc-sys` uses its prebuilt assembly objects.

### Build fails with a CMake 4 compatibility error

Bundled native dependencies such as `libopus` may require a lower minimum CMake policy version. `.cargo/config.toml` sets `CMAKE_POLICY_VERSION_MINIMUM = "3.5"` by default; if your environment overrides it, export `CMAKE_POLICY_VERSION_MINIMUM=3.5` before running Cargo.

### What is a TOFU certificate prompt or mismatch warning?

On first connection to a server, `emumble` records the server certificate's SHA-256 fingerprint using Trust-On-First-Use (TOFU). If the server later presents a different certificate, `emumble` displays a mismatch warning and never silently overwrites the pinned fingerprint. Confirm with the server administrator before trusting a changed certificate.

### How are client certificates and sensitive files handled?

`emumble` supports `.pem` and `.p12` (PKCS#12) client identities, including passphrase-protected keys. On Unix systems, managed identity certificates and sensitive config files are written with owner-only (`0600`) permissions.

### How do themes and color schemes work?

Open **Settings → Interface → Appearance** to choose a **Theme** (`Dark`, `Light`, or `System`) independently from a **Color scheme** (`Default`, a bundled built-in scheme, or a custom JSON scheme). Bundled schemes include `Catppuccin`, `Gruvbox`, `Nord`, `Rosé Pine`, and `Solarized`. Color schemes define both a `dark` and a `light` palette; the selected theme picks which variant is rendered, and `System` follows the host OS dark-mode preference.

Hovering a theme or color scheme previews it across the whole app without saving; click it and save settings to apply. Bundled schemes are read-only. Each custom color scheme is stored as JSON in `<config_dir>/themes/<id>.json`:

```json
{
  "schema_version": 2,
  "id": "ocean",
  "name": "Ocean",
  "dark": {
    "colors": {
      "bg": "#0b1220",
      "card": "#111a2b",
      "card_border": "#ffffff0d",
      "text": "#e6edf7",
      "text_secondary": "#93a4bd",
      "separator": "#ffffff0e",
      "control_track": "#ffffff0d",
      "control_off": "#ffffff16",
      "indicator": "#334155",
      "knob": "#f8fafc",
      "hover": "#ffffff04",
      "press": "#ffffff08",
      "shadow": "#0000006b",
      "shadow_soft": "#00000047",
      "edge": "#0000004d",
      "knob_shadow": "#0000004d"
    },
    "accents": ["#38bdf8", "#a78bfa", "#f472b6", "#fbbf24", "#34d399", "#94a3b8"]
  },
  "light": {
    "colors": {
      "bg": "#f8fafc",
      "card": "#ffffff",
      "card_border": "#0f172a1a",
      "text": "#0f172a",
      "text_secondary": "#475569",
      "separator": "#0f172a14",
      "control_track": "#0f172a12",
      "control_off": "#0f172a22",
      "indicator": "#94a3b8",
      "knob": "#0f172a",
      "hover": "#0f172a08",
      "press": "#0f172a12",
      "shadow": "#0f172a33",
      "shadow_soft": "#0f172a1f",
      "edge": "#0f172a26",
      "knob_shadow": "#0f172a26"
    },
    "accents": ["#0284c7", "#7c3aed", "#db2777", "#d97706", "#059669", "#64748b"]
  }
}
```

Colors accept `#rgb`, `#rrggbb`, or `#rrggbbaa`. The `id` must match the JSON filename stem. Legacy schema v1 single-variance theme files are migrated automatically by mirroring their palette into both variants.

### Where are configuration files, certificates, and logs stored?

- **Linux:** Follows XDG base directories — `~/.config/emumble` (config), `~/.local/share/emumble` (data & `certs/`), and `~/.local/state/emumble/logs` (logs).
- **Windows:** Uses `%APPDATA%\emumble` (config) and `%LOCALAPPDATA%\emumble` (data, `certs\`, and `logs\`).

## Contributing & Tests

Contributions are welcome! Before opening a pull request, please review the repository documentation:

- [AGENTS.md](AGENTS.md) — Repository conventions and the 300-line small-file policy (`README.md`, `AGENTS.md`, and lockfiles are exempt).
- [PROJECT.md](PROJECT.md) — Workspace crate DAG and foundational architecture overview.
- [TEST_INFRA.md](TEST_INFRA.md) & [TEST_READY.md](TEST_READY.md) — End-to-end test suite layout and verification guide.

Run the standard checks locally:

```bash
python3 -B scripts/check_file_sizes.py
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
./e2e_tests/run_e2e.sh
```

The workspace is split into six focused crates: `emumble-core`, `emumble-mumble`, `emumble-audio`, `emumble-media`, `emumble-vdo`, and `emumble-app` (the `emumble` binary).

## License

`emumble` is dual-licensed under either of the following, at your option:

- **MIT License** — see [LICENSE-MIT](LICENSE-MIT)
- **Apache License, Version 2.0** — see [LICENSE-APACHE](LICENSE-APACHE)

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this repository by you, as defined in the Apache-2.0 license, shall be dual-licensed as above, without any additional terms or conditions.
