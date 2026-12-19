# Project: emumble (Phase 1)

## Overview
`emumble` is a cross-platform (Linux & Windows) native Mumble + VDO.ninja client written in Rust (`edition = "2024"`) using the `rune` UI framework (`anomalyco/rune` pinned at `974a6c17c2a99c0d04e817ebe3fb7d29394bd37b`).
Phase 1 implements GitHub Issues `#1` and `#2` across a decoupled 6-crate Cargo workspace with dual-target Linux/MinGW-Windows toolchain/CI support, structured logging + `tokio`-to-`rune` async UI bridge, and versioned atomic persistence/configuration/TOFU/identity storage.
Issues `#3`–`#17` (`[Phase 2]`–`[Phase 6]`) are out of Phase 1 implementation scope, though their forward interface and schema constraints are captured below.

---

## Architecture

### Crate Dependency DAG (Strict Acyclic Invariant)
```text
                      ┌────────────────────────┐
                      │      emumble-app       │  ([[bin]] "emumble": rune UI,
                      │  main / logging /      │   tracing-subscriber, tokio rt,
                      │  bridge / state        │   UiWaker, rustls provider init)
                      └──┬────┬─────┬─────┬────┘
           ┌─────────────┘    │     │     └─────────────┐
           ▼                  ▼     ▼                   ▼
   ┌───────────────┐  ┌─────────────┐  ┌──────────────┐  ┌──────────────┐
   │emumble-mumble │  │emumble-audio│  │emumble-media │  │ emumble-vdo  │
   │  (Traits/TLS) │  │  (Traits)   │  │   (Traits)   │  │   (Traits)   │
   └───────┬───────┘  └──────┬──────┘  └──────┬───────┘  └──────┬───────┘
           │                 │                │                 │
           └─────────────────┴────────┬───────┴─────────────────┘
                                      ▼
                            ┌──────────────────┐
                            │   emumble-core   │  (IDs, errors, events, UiWaker,
                            │ (Zero rune deps) │   paths, atomic storage, versioned
                            └──────────────────┘   config, TOFU, identities, store)
```

### Architectural Invariants
1. **`emumble-core` is `rune`-free**: Zero dependency on `rune` or any `rune-*` crate so protocol/audio/media/vdo crates and headless tests compile fast without GPU/windowing dependencies.
2. **Sibling domain crates never depend on each other**: `emumble-mumble`, `emumble-audio`, `emumble-media`, and `emumble-vdo` depend **only** on `emumble-core` (plus non-UI runtime/crypto crates). Cross-domain messaging/DTOs live in `emumble-core` and are wired in `emumble-app`.
3. **Platform `unsafe`/FFI isolation**: Platform-specific code and future FFI bindings are isolated inside owning crates behind `#[cfg(target_os = ...)]`. Heavy native C-FFI crates (`ffmpeg-next`, `pipewire`, `audiopus`) remain deferred/feature-gated in Phase 1 while `devenv.nix`, `.cargo/config.toml`, and CI provision and verify toolchain readiness.
4. **Standardized TLS Crypto Provider**: Workspace standardizes on `rustls` `0.23` with `aws-lc-rs` (`default-features = false, features = ["aws_lc_rs", "logging", "std", "tls12"]`), matching `mumble-client-protocol` and cross-compiling cleanly to `x86_64-pc-windows-gnu` with `nasm` / `AWS_LC_SYS_PREBUILT_NASM=1` (avoiding `ring`, which fails Linux→MinGW GCC per `briansmith/ring#1363`).
5. **Rust 2024 Safety**: Unit tests must NOT mutate process environment via `unsafe { std::env::set_var(...) }`; path resolution uses injectable env lookup (`AppPaths::resolve_for`).

---

## Code Layout
```text
/home/antigravity/LuizSSampaio/emumble/
├── Cargo.toml                              # Virtual workspace (resolver = "3", exclude = ["e2e_tests"])
├── Cargo.lock                              # Locked dependencies (preserving rune rev 974a6c17)
├── .cargo/config.toml                      # MinGW x86_64-pc-windows-gnu linker/ar/cross settings
├── .github/workflows/ci.yml                # fmt, clippy, test, Linux + Windows (MinGW & native) CI
├── devenv.nix                              # Nix dev shell (Linux native + MinGW cross + FFmpeg/PipeWire/Opus/nasm)
├── crates/
│   ├── emumble-core/
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── error.rs
│   │   │   ├── ids.rs
│   │   │   ├── events.rs
│   │   │   ├── paths.rs
│   │   │   ├── storage.rs
│   │   │   ├── store.rs
│   │   │   └── config/
│   │   │       ├── mod.rs
│   │   │       ├── migration.rs
│   │   │       ├── bookmarks.rs
│   │   │       ├── tofu.rs
│   │   │       ├── identity.rs
│   │   │       ├── audio.rs
│   │   │       ├── overrides.rs
│   │   │       ├── vdo.rs
│   │   │       └── ui.rs
│   │   └── tests/
│   │       └── persistence_tests.rs
│   ├── emumble-mumble/
│   │   ├── Cargo.toml
│   │   └── src/{lib.rs,traits.rs}
│   ├── emumble-audio/
│   │   ├── Cargo.toml
│   │   └── src/{lib.rs,traits.rs}
│   ├── emumble-media/
│   │   ├── Cargo.toml
│   │   └── src/{lib.rs,traits.rs}
│   ├── emumble-vdo/
│   │   ├── Cargo.toml
│   │   └── src/{lib.rs,traits.rs}
│   └── emumble-app/
│       ├── Cargo.toml                      # [[bin]] name = "emumble" (lib + bin or bin + tests)
│       ├── src/
│       │   ├── lib.rs                      # Exposes logging, bridge, state for testing
│       │   ├── main.rs                     # Entrypoint: logging, ConfigStore, tokio bridge, rune::run
│       │   ├── logging.rs
│       │   ├── bridge.rs
│       │   └── state.rs
│       └── tests/
│           └── bridge_tests.rs
└── e2e_tests/                              # Standalone opaque-box E2E suite (own [workspace] table, created by E2E Track)
```

---

## Feature Inventory
Every Survey feature from Issues `#1` and `#2` is assigned to a milestone (none unassigned):

| # | Feature | Description | Issue | Milestone | Source |
|---|---------|-------------|-------|-----------|--------|
| F1 | Cargo Workspace Separation | Virtual Cargo workspace splitting `emumble-core`, `emumble-mumble`, `emumble-audio`, `emumble-media`, `emumble-vdo`, `emumble-app` (`emumble` bin) with acyclic DAG & zero `rune` in `emumble-core`. | `#1` | M1 | survey |
| F2 | Core Domain Models, Errors & Event Bus | `EmumbleError`, domain IDs (`ServerId`, `IdentityId`, `ServerEndpointKey`, `UserKey`, `UserOverrideKey`), `BackendCommand`, `AppEvent`, `UiWaker` in `emumble-core`. | `#1` | M1 | survey |
| F3 | Domain Service Crate Boundaries | Decoupled trait/service/DTO skeletons in `emumble-mumble`, `emumble-audio`, `emumble-media`, `emumble-vdo` depending only on `emumble-core` (+ `#[cfg]` platform seams). | `#1` | M3 | survey |
| F4 | Structured Logging (`tracing`) | `tracing` + `tracing-subscriber` (`EnvFilter`, `RUST_LOG`, non-blocking logs/stderr, secret redaction) initialized cleanly at startup. | `#1` | M4 | survey |
| F5 | Async-to-UI Bridge (`tokio` ↔ `rune`) | Background `tokio` runtime communicating with `rune` UI via `AppHandle::wake()`/`update()` + `AppSpec::poll` + `UiWaker` without blocking frames. | `#1` | M4 | survey |
| F6 | Linux Native Toolchain (`devenv.nix`) | Declare FFmpeg dev libs, `libpipewire`, `libpulseaudio`, X11/XShm/XFixes/Xrandr/Xcomposite/xcb, `dbus`, `libopus`, `alsa-lib`, `nasm`, `libclang` + `LD_LIBRARY_PATH` in `devenv.nix`. | `#1` | M5 | survey |
| F7 | Windows Cross-Toolchain & `rustls` (`aws-lc-rs`) | Configure `devenv.nix` & `.cargo/config.toml` for `x86_64-pc-windows-gnu` (MinGW `CC/CXX/AR`, `FFMPEG_DIR`, `PKG_CONFIG_ALLOW_CROSS`, `nasm`) & verify `rustls` `aws-lc-rs` compilation on Linux & MinGW. | `#1` | M5 | survey |
| F8 | Cross-Platform GitHub Actions CI | `.github/workflows/ci.yml` running `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, Linux & Windows (`x86_64-pc-windows-gnu` + native) checks. | `#1` | M5 | survey |
| F9 | Cross-Platform Dir Resolution (`AppPaths`) | Linux XDG (`$XDG_CONFIG_HOME/emumble`, `$XDG_DATA_HOME/emumble`, `$XDG_STATE_HOME/emumble/logs`, ignoring relative/empty XDG vars) & Windows (`%APPDATA%\emumble`, `%LOCALAPPDATA%\emumble`) with `resolve_for`. | `#2` | M2 | survey |
| F10 | Atomic File Persistence & `0600` Perms | Sibling temp file (`NamedTempFile::new_in`), `0o600` Unix mode on secret files (`0o700` dir), `sync_all`, rename with Windows retry, corrupt-file preservation, cleanup on error. | `#2` | M2 | survey |
| F11 | Versioned Models & Schema Migration | `schema_version` (`CURRENT_SCHEMA_VERSION = 1`), `#[serde(default)]`, `v0 -> v1` migration hooks, explicit `UnsupportedSchemaVersion` error on future versions. | `#2` | M2 | survey |
| F12 | Server Bookmarks Store | Ordered `Vec<ServerBookmark>` with stable `ServerId`, `label`, `host`, `port` (default `64738`), `username`, redacted `password`/`access_tokens`, `identity_id`, `auto_connect`, `last_channel`, CRUD + reorder. | `#2` | M2 | survey |
| F13 | TOFU Trusted Server Certs Store | `(host, port)` normalized lookup (`Unknown` / `Matched` / `Mismatch`), canonical `sha256_hex`, `sha1_hex`, `subject`, `issuer`, `valid_from`, `valid_until`, timestamps; never auto-overwrites mismatch. | `#2` | M2 | survey |
| F14 | Client Identities & Cert Storage Metadata | `ClientIdentityMeta` + managed `.pem`/`.p12` storage in `certs_dir` with `0o600` Unix perms, SHA-1/SHA-256 hashes, safe ID validation, redacted `Debug`. | `#2` | M2 | survey |
| F15 | Audio, Voice Transmission & DSP Settings | `AudioSettings` (`input/output_device_id`, `TransmissionMode`, `ptt_shortcut`, `ptt_release_delay_ms`, `vad_threshold_db`, `vad_hold_ms`, AEC/NS/AGC, `master_output_gain` `0.0..=2.0`, Opus presets) with validation. | `#2` | M2 | survey |
| F16 | Per-User Local Overrides Store | Keyed by `(server_id, user_cert_hash_or_name)` (`UserOverrideKey`) storing validated/clamped `volume` (`0.0..=2.0`, default `1.0`, rejects/sanitizes `NaN`) and `muted` (`bool`). | `#2` | M2 | survey |
| F17 | VDO.ninja & UI Settings + `ConfigStore` | `VdoSettings` (default `"wss://wss.vdo.ninja"`, STUN/TURN, presets, encoder preference, audio loopback), `UiSettings` (`#17` theme/density/shortcuts/tray), unified `ConfigStore` + full unit/integration tests. | `#2` | M2 | survey |
| F18 | Final Integration, E2E Suite & Hardening | Integrate `ConfigStore` + domain crates into `emumble-app`; pass 100% E2E Tests (Tiers 1–4) and Tier 5 white-box adversarial coverage hardening. | `#1`, `#2` | M6 | survey |

---

## Milestones

| # | Name | Scope | Dependencies | Status |
|---|------|-------|-------------|--------|
| M1 | Workspace Foundation & Core Contracts | Root `Cargo.toml`, `Cargo.lock` (preserving `rune` `974a6c17`), `crates/emumble-core` foundational contracts (`error`, `ids`, `events`, module stubs for M2), workspace member `Cargo.toml` + stubs, migrate `src/main.rs` -> `crates/emumble-app` (remove root `src/`). | none | DONE (`f95e1a17c159081cdfaef1e4cf8f16cb`: 20 tests, CLEAN) |
| M2 | `emumble-core` Persistence & Config Engine | Implement `paths.rs`, `storage.rs`, `config/{mod,migration,bookmarks,tofu,identity,audio,overrides,vdo,ui}.rs`, `store.rs`, and full unit/integration test suite (`persistence_tests.rs`). | M1 | DONE (`58` unit + `4` integration = `62` tests, `0` warnings; `identities.toml` hardened to `0o600`) |
| M3 | Domain Service Crates | Implement decoupled domain traits, DTOs, `#[cfg]` platform stubs, and unit tests in `crates/emumble-{mumble,audio,media,vdo}` (including `rustls` `aws-lc-rs` crypto provider config & test in `emumble-mumble`). | M1 | DONE (`emumble-mumble`: `18`, `emumble-audio`: `10`, `emumble-media`: `9`, `emumble-vdo`: `10` = `47` tests) |
| M4 | App Shell, Logging & Async-to-UI Bridge | Implement `crates/emumble-app/src/{lib.rs,main.rs,logging.rs,bridge.rs,state.rs}` and `tests/bridge_tests.rs` (`tracing-subscriber`, `tokio` multi-thread runtime, `AppHandle`/`AppSpec::poll`/`UiWaker` bridge). | M1 | DONE (`1` lib + `21` bridge tests; CRLF log escaping & Windows `std::fs::Permissions` import fixed) |
| M5 | Linux/Windows Toolchain & GitHub Actions CI | Update `devenv.nix` and `.cargo/config.toml`, create `.github/workflows/ci.yml`, and verify Linux + `x86_64-pc-windows-gnu` cross-compilation (including `rustls` `aws-lc-rs` + `nasm`). | M1 | DONE (`x86_64-pc-windows-gnu` check clean; `ci.yml` `main` concurrency guard fixed) |
| M6 | Final Milestone: Integration, E2E Pass & Hardening | Integrate `ConfigStore` & domain stubs in `emumble-app`; pass E2E Tiers 1→2→3→4; verify workspace fmt/clippy/test/doc/MinGW. | M2, M3, M4, M5, E2E | DONE (`services.rs` + `4` integration tests; `135/135` workspace tests + `SUMMARY: PASS=54 FAIL=0 SKIP=3`) |

*(Parallel Track)*: **E2E Testing Track** — DONE (`TEST_INFRA.md`, `TEST_READY.md`, `49` Python structural checks + `17/17` self-tests + `151` Rust E2E tests = `200` invariants passing, `SUMMARY: PASS=54 FAIL=0 SKIP=3`; `ENV-NIX`/`ENV-SHELLCHECK`/`ENV-YAMLLINT` skipped because those host CLIs are absent).

---

## Interface Contracts

### `emumble-core::error`
- `pub enum EmumbleError`:
  - `PathResolution(String)`
  - `StorageIo { path: PathBuf, #[source] source: std::io::Error }`
  - `ConfigParse { path: PathBuf, message: String }`
  - `UnsupportedSchemaVersion { found: u32, max_supported: u32 }`
  - `Validation(String)`
  - `NotFound(String)`
  - `Protocol(String)`
  - `Audio(String)`
  - `Media(String)`
  - `Vdo(String)`

### `emumble-core::ids`
- `pub struct ServerId(String)` — stable non-empty ID (`ServerId::new_v4()`, `parse()`, `as_str()`); safe against path traversal.
- `pub struct IdentityId(String)` — validated ID (`[A-Za-z0-9_-]+`, no `/` or `..`) safe for filename construction inside `certs_dir`.
- `pub struct ServerEndpointKey { pub host: String, pub port: u16 }` — `new(host, port)` normalizes `host` (`trim().to_ascii_lowercase()`) and validates non-empty host + `port > 0`.
- `pub enum UserKey { CertHash(String), Name(String) }` — `CertHash` normalized lowercase hex.
- `pub struct UserOverrideKey { pub server_id: ServerId, pub user: UserKey }`.

### `emumble-core::events`
- `pub trait UiWaker: Send + Sync + 'static { fn wake(&self); }`
- `pub enum ConnectionPhase { Disconnected, Connecting, TofuPromptRequired, Connected, Reconnecting, Disconnecting }`
- `pub enum NoticeLevel { Info, Warning, Error }`
- `pub enum BackendCommand { Connect { ... }, Disconnect, TofuDecision { endpoint: ServerEndpointKey, sha256_hex: String, remember: bool, accept: bool }, Shutdown }`
- `pub enum AppEvent { ConnectionStateChanged(ConnectionPhase), TofuChallenge { endpoint: ServerEndpointKey, cert: TrustedServerCertSummary, previous_sha256: Option<String> }, Notification { level: NoticeLevel, message: String }, BackendReady }`
*(Note: `TrustedServerCertSummary` or `tofu::TrustedServerCert` avoids breaking M1 before M2 fills `config::tofu`; M1 defines lightweight DTOs in `events.rs` or re-exports!)*

### `emumble-core::paths` (`AppPaths`)
- `pub enum TargetPlatform { Linux, Windows }`
- `pub struct AppPaths { pub config_dir: PathBuf, pub data_dir: PathBuf, pub certs_dir: PathBuf, pub logs_dir: PathBuf }`
- `AppPaths::resolve() -> Result<Self, EmumbleError>`
- `AppPaths::resolve_for(platform: TargetPlatform, env: impl Fn(&str) -> Option<OsString>) -> Result<Self, EmumbleError>`
  - Linux: `config_dir = $XDG_CONFIG_HOME/emumble` (fallback `$HOME/.config/emumble`; relative/empty XDG ignored); `data_dir = $XDG_DATA_HOME/emumble` (fallback `$HOME/.local/share/emumble`); `logs_dir = $XDG_STATE_HOME/emumble/logs` (fallback `$HOME/.local/state/emumble/logs`); `certs_dir = data_dir/certs`.
  - Windows: `config_dir = %APPDATA%\emumble` (fallback `%USERPROFILE%\AppData\Roaming\emumble`); `data_dir = %LOCALAPPDATA%\emumble` (fallback `%USERPROFILE%\AppData\Local\emumble`); `certs_dir = data_dir\certs`; `logs_dir = data_dir\logs`.
- Methods: `config_file()`, `bookmarks_file()`, `trusted_certs_file()`, `identities_file()`, `user_overrides_file()`, `managed_identity_path(id: &IdentityId, ext: &str)`.

### `emumble-core::storage`
- `pub enum FileSensitivity { Standard, Secret }`
- `pub fn write_atomic(path: &Path, bytes: &[u8], sensitivity: FileSensitivity) -> Result<(), EmumbleError>`
- `pub fn read_optional_string(path: &Path) -> Result<Option<String>, EmumbleError>`
- `pub fn read_optional_bytes(path: &Path) -> Result<Option<Vec<u8>>, EmumbleError>`

### `emumble-core::config` & `emumble-core::store`
- `CURRENT_SCHEMA_VERSION: u32 = 1`
- `ConfigStore::open(paths: AppPaths) -> Result<Self, EmumbleError>` (and `load_*`, `save_*`, CRUD/reorder/TOFU lookup/identity storage/override helpers).

### `emumble-{mumble,audio,media,vdo}` ↔ `emumble-app`
- Each domain crate exposes async/sync trait boundaries + stub implementations returning `EmumbleError::...` or default snapshots, depending strictly on `emumble-core`.
- `emumble-app` exports `logging::init_logging`, `bridge::{UiBridge, BridgeHandle}`, `state::AppState`, and `main.rs` connecting `rune` + `tokio` + `tracing`.
