# Repository Agent Rules

## Mandatory Small-File Policy

**Large files are prohibited in this repository.** Every hand-written source, test, script, config, and documentation file must stay small, focused, and easy to review.

### Hard Limits
- **Maximum file length:** **300 lines** per file (measured by newline/line count, enforced by `scripts/check_file_sizes.py` and CI).
- **Target length:** **80–250 lines** per file. Split before approaching the 300-line ceiling rather than squeezing code onto fewer lines.
- **Applies to:** `.rs`, `.py`, `.sh`, `.nix`, `.toml`, `.yml`, `.yaml`, and `.md` files.
- **Exempt:** `README.md`, `AGENTS.md`, generated lockfiles (`Cargo.lock`, `devenv.lock`), build outputs (`target/`), `.git/`, `__pycache__/`, and local scratch state (`.agents/`).

### How to Structure Code
1. **Split by responsibility**, not arbitrarily by line number:
   - Rust modules: turn `foo.rs` into `foo.rs` (module root / re-exports) + `foo/<concern>.rs` submodules, or `foo/mod.rs` + `foo/<concern>.rs`. Preserve public APIs with `pub use`.
   - Rust unit tests: put `#[cfg(test)]` suites in sibling `tests.rs` (or `tests/<topic>.rs`) files rather than growing implementation files past 300 lines.
   - Rust integration tests: use `tests/<suite>/main.rs` as a slim entrypoint with `tests/<suite>/*.rs` submodules so Cargo keeps one test binary per suite without `#[path]` attributes.
   - Python packages: turn large modules into packages (`<pkg>/__init__.py` re-exporting the public surface + focused `<pkg>/<concern>.py` modules).
   - Shell scripts: keep entrypoints thin and `source` focused helper scripts from a sibling `scripts/` directory.
2. **Do not game the limit:** Never collapse multi-line code into unreadable one-liners, remove helpful comments/docstrings, strip test coverage, or disable checks to fit under 300 lines.
3. **Never add new code directly to a file near the limit:** If your change would push a file over 300 lines, split it into smaller cohesive files in the same change.

## Verification Commands

Run from the repository root:

```bash
python3 -B scripts/check_file_sizes.py
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
./e2e_tests/run_e2e.sh
```

- Root `Cargo.toml` sets `default-members = ["crates/emumble-app"]`, so a bare `cargo test` only tests the app. Always use `--workspace` or `-p <crate>`.
- Focused tests: `cargo test -p <crate> <test_name>`; integration suites use `--test <suite>` (e.g. `--test bridge_tests`).
- `e2e_tests/` is a **separate Cargo workspace** excluded from the root workspace, with its own `Cargo.lock`. Root `cargo fmt/clippy/test --workspace` does not cover it.
- `./e2e_tests/run_e2e.sh` defaults to all 4 tiers; use `--tier 1|2|3|4`, `--structural-only`, or `--list`. It runs Python 3 stdlib structural checks plus Rust tests filtered by `e2e_t1_`…`e2e_t4_` prefixes and also invokes workspace cargo checks. `E2E_STRICT_ENV=1` promotes skipped environment-tool checks to failures.
- Single E2E Rust test: `cargo test --manifest-path e2e_tests/Cargo.toml -- e2e_t1_` (or `--test <suite> <name>`).
- E2E structural-check self-tests (slow, fixture-based): `python3 -m unittest discover -s e2e_tests/checks -p 'test_self_checks*.py'`.

## Architecture & Enforced Invariants

- Six-crate Rust 2024 workspace (`resolver = "3"`): `emumble-core`, `emumble-mumble`, `emumble-audio`, `emumble-media`, `emumble-vdo`, `emumble-app`. The `emumble` binary lives in `crates/emumble-app/src/main.rs`; `lib.rs` exposes app internals for tests.
- Dependency direction: `emumble-core` has **no** `rune*`, sibling-workspace, or TLS/crypto (`rustls`, `aws-lc-*`, `ring`) dependencies. The four domain crates may depend on `emumble-core` plus non-UI runtime/crypto crates, but never on each other or `rune*`. `emumble-app` wires all crates together; cross-domain DTOs/events live in `emumble-core`.
- TLS standard is `rustls` 0.23 with `aws-lc-rs` (`default-features = false`, no `ring` feature anywhere in manifests, lockfiles, or resolved trees).
- `e2e_tests/checks/` assertions guard repo-wide invariants that plain cargo checks do not:
  - exact 6 workspace members, virtual root workspace excluding `e2e_tests`, and `Cargo.lock` pinning `rune` rev `974a6c17c2a99c0d04e817ebe3fb7d29394bd37b`;
  - exact count of 49 registered structural checks and required CI command shapes in `.github/workflows/ci.yml`;
  - no `std::env::set_var` / `remove_var` anywhere under `crates/*/{src,tests}` — use `AppPaths::resolve_for` or per-command `env(...)` instead;
  - no `todo!` / `unimplemented!` in non-test domain runtime code, and all non-test `unsafe`/`extern` in domain crates must be `#[cfg(target_os = ...)]`-gated;
  - platform override/toolchain declarations in `devenv.nix` and `.cargo/config.toml` must stay aligned with CI.
  If you intentionally change workspace membership, CI, toolchains, or E2E checks, update the corresponding E2E checks and self-tests (and exact-count assertions) in the same change.
- Persistence/config entrypoints are `AppPaths` and `ConfigStore` in `emumble-core`; secret files are written atomically with Unix `0600` permissions. Keep schema-versioning/migration/default hooks when changing persisted TOML models.

## Toolchain / Platform Gotchas

- Use `devenv shell` (or install the Linux dev packages from `README.md`) so native libraries (`opus`, ALSA, PulseAudio, PipeWire, FFmpeg, X11/Wayland, Vulkan, D-Bus) and `LD_LIBRARY_PATH` are present. CI runs all jobs via devenv.
- `.cargo/config.toml` sets `CMAKE_POLICY_VERSION_MINIMUM = "3.5"` and Windows GNU cross defaults. Do not add a global `PKG_CONFIG_ALLOW_CROSS=1`; it leaks host `.pc` files into cross builds. Keep cross env target-scoped (`*_x86_64_pc_windows_gnu`).
- Windows cross-builds target `x86_64-pc-windows-gnu` and need a prebuilt MinGW FFmpeg SDK via `FFMPEG_DIR` (see `.github/workflows/ci.yml`); prefer the devenv scripts `check-linux`, `check-windows`, `build-windows`. `AWS_LC_SYS_PREBUILT_NASM=1` is only a fallback when `nasm` is absent. CI cross job builds/checks only — it does not run tests.
- `CARGO_HOME` may be non-default (e.g. `/opt/cargo`); never assume `~/.cargo` exists. Non-Rust E2E tooling uses Bash + Python 3 stdlib only (no PyYAML/shellcheck/yamllint dependencies).

## Documentation Pointers

- `README.md`: build/prereqs/runtime troubleshooting and config/cert/log locations.
- `PROJECT.md`, `TEST_INFRA.md`, `TEST_READY.md`: Phase 1 planning/overview docs; some file trees, absolute paths, and check counts are stale. Trust `Cargo.toml`, scripts, CI config, and the E2E checks over those prose descriptions.
- Releases build on `v*` tags via `.github/workflows/release.yml` and `packaging/{linux,windows}/`.
