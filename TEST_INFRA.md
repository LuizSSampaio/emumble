# E2E Testing Infrastructure — `LuizSSampaio/emumble` (Phase 1)

**Owner:** E2E Testing Track (`e2e_orch_r1`)  
**Scope:** Opaque-box Phase 1 E2E test suite covering Features `F1`–`F17` (GitHub Issues `#1` & `#2`) across 4 Tiers (`200` planned checks/scenarios).  
**Target Ready Signal:** `TEST_READY.md` (published only after compilation against landed M1–M4 APIs and `GATE_STATUS.md` PASS).

---

## 1. Design Principles & Isolation Guarantees

1. **Opaque-Box & Requirement-Driven:** Every test verifies externally observable contracts from `PROJECT.md § Feature Inventory`, `PROJECT.md § Interface Contracts`, and GitHub Issues `#1` & `#2` (public Rust APIs, CLI/binary behavior, Cargo metadata/manifests, filesystem artifacts/permissions, Nix/TOML/YAML toolchain declarations). Tests never inspect internal private fields or hardcode trivial assertions.
2. **Strict Cargo Workspace Decoupling:**
   - All E2E harness code, scripts, and integration tests live exclusively under `/home/antigravity/LuizSSampaio/emumble/e2e_tests/`.
   - `e2e_tests/Cargo.toml` declares an empty `[workspace]` table so Cargo treats `e2e_tests/` as an independent workspace root (`e2e_tests/Cargo.lock`, `e2e_tests/target/`).
   - `e2e_tests/.gitignore` ignores `/target` so root `git status` remains clean.
   - Root `Cargo.toml` excludes `e2e_tests` (`exclude = ["e2e_tests"]`), ensuring root `cargo fmt --check`, `cargo clippy --workspace`, and `cargo test --workspace` are never impacted by `e2e_tests`.
   - The E2E Track NEVER modifies root `Cargo.toml`, `Cargo.lock`, `crates/*`, `devenv.nix`, `.cargo/config.toml`, or `.github/*`.
3. **Zero External Script Dependencies:** Non-Rust verification scripts use **Bash 5+ and Python 3.12 stdlib only** (`tomllib`, `json`, `re`, `pathlib`, `subprocess`, `stat`, `unittest`, `tempfile`) plus `cargo` CLI (`metadata`, `tree`, `fmt`, `clippy`, `test`, `check`, `doc`). Zero reliance on `PyYAML`, `shellcheck`, or `yamllint` (optional `ruby -ryaml` syntax check if present).
4. **Rust 2024 & Environment Hygiene:**
   - Tests NEVER mutate process-global environment variables (`std::env::set_var` / `remove_var`). Path tests use `AppPaths::resolve_for(platform, closure)` and isolated `tempfile::TempDir` instances; subprocess CLI tests pass isolated `XDG_*` / `HOME` via `std::process::Command::env(...)`.
   - Never assume `~/.cargo` exists (`CARGO_HOME` may be `/opt/cargo`). Never force `--offline` by default.
   - For ambiguous unpinned boundaries (TOML vs JSON format, clamping vs validation rejection on out-of-range floats, redaction placeholder text, corrupt-file quarantine vs parse error), tests assert the semantic invariant rather than brittle format details.

---

## 2. Directory & Harness Architecture

```text
/home/antigravity/LuizSSampaio/emumble/
├── TEST_INFRA.md                           # This architecture & traceability spec
├── TEST_READY.md                           # Published ONLY after full verification PASS
└── e2e_tests/
    ├── .gitignore                          # Contains `/target`
    ├── Cargo.toml                          # Standalone crate with empty `[workspace]`
    ├── run_e2e.sh                          # Executable CLI: --tier 1..4 | --all | --list | --help
    ├── checks/                             # Python 3 stdlib structural, toolchain, CI & CLI checks
    │   ├── __init__.py
    │   ├── common.py                       # Repo/Cargo/YAML/Nix inspection helpers & counters
    │   ├── tier1_structural.py             # F1, F3, F6, F7, F8 Tier 1 structural/CLI checks
    │   ├── tier2_structural.py             # F1, F3, F6, F7, F8 Tier 2 negative/boundary checks
    │   ├── tier3_structural.py             # T3-01, T3-08, T3-09 structural pair checks
    │   ├── tier4_structural.py             # T4-10 full workspace/toolchain/CI + binary smoke workflow
    │   └── test_self_checks.py             # Unit tests for check modules (isolated mktemp fixtures)
    └── tests/                              # Standalone Rust opaque-box integration tests
        ├── support_core/mod.rs             # Thin adapter for F2/F9–F17 emumble-core contracts
        ├── support_app/mod.rs              # Thin adapter for F3/F4/F5/F7 domain & emumble-app APIs
        ├── core_models_e2e.rs              # F2 Tier 1 & Tier 2 (e2e_t1_f02_*, e2e_t2_f02_*)
        ├── paths_storage_e2e.rs            # F9, F10 Tier 1 & Tier 2 (e2e_t1_f09/10_*, e2e_t2_f09/10_*)
        ├── migration_bookmarks_e2e.rs      # F11, F12 Tier 1 & Tier 2 (e2e_t1_f11/12_*, e2e_t2_f11/12_*)
        ├── tofu_identities_e2e.rs          # F13, F14 Tier 1 & Tier 2 (e2e_t1_f13/14_*, e2e_t2_f13/14_*)
        ├── settings_overrides_e2e.rs       # F15, F16, F17 Tier 1 & Tier 2 (e2e_t1_f15/16/17_*, e2e_t2_*)
        ├── domains_tls_e2e.rs              # F3 runtime stubs + F7 aws-lc-rs TLS runtime checks
        ├── logging_bridge_e2e.rs           # F4, F5 Tier 1 & Tier 2 (e2e_t1_f04/05_*, e2e_t2_f04/05_*)
        ├── tier3_core_pairs_e2e.rs         # T3-11..T3-20 (e2e_t3_11_* .. e2e_t3_20_*)
        ├── tier3_platform_pairs_e2e.rs     # T3-02..T3-07, T3-10 (e2e_t3_02_* .. e2e_t3_10_*)
        └── tier4_workflows_e2e.rs          # T4-01..T4-09 (e2e_t4_01_* .. e2e_t4_09_*)
```

### Runner CLI (`e2e_tests/run_e2e.sh`)
- **Flags:**
  - `--tier 1` | `--tier 2` | `--tier 3` | `--tier 4`: Runs the Python structural checks for that tier AND filters Cargo tests by `-- e2e_t1_`, `-- e2e_t2_`, `-- e2e_t3_`, or `-- e2e_t4_`.
  - `--all`: Runs Tiers 1 → 2 → 3 → 4 sequentially and reports an aggregated `PASS` / `FAIL` / `SKIP` ledger.
  - `--structural-only`: Runs only the Python/Cargo-metadata/toolchain/CI checks (`E2E-M1` progressive testability mode prior to Rust E2E compilation).
  - `--list`: Lists all registered Tier 1–4 check IDs without executing mutating builds.
  - `--help`: Prints usage and exits `0`.
- **Environment-Conditional Policy:**
  - Mandatory host checks (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo metadata` DAG checks, static `devenv.nix`/`.cargo/config.toml`/`.github/workflows/ci.yml` checks, `e2e_tests` Rust suite, headless binary checks) ALWAYS run and fail non-zero on error.
  - Host-absent cross/external tools (`x86_64-pc-windows-gnu` target + `x86_64-w64-mingw32-gcc` + `nasm`, `devenv`/`nix`, `shellcheck`/`yamllint`) log an explicit `[SKIP]` reason unless `E2E_STRICT_ENV=1` is set (which promotes skips to failures).
  - `run_e2e.sh` exits `0` ONLY when `FAIL == 0` and `PASS > 0`.

---

## 3. 4-Tier Coverage Matrix (`F1`–`F17` -> `200` Tests)

| Feature | Tier 1 (Happy Path) | Tier 2 (Boundary/Corner) | Tier 3 (Pairwise Inclusion) | Tier 4 (Workflow Inclusion) | Primary Layer |
|---|---|---|---|---|---|
| **F1** Workspace Separation | `T1-F1-01..05` (5) | `T2-F1-01..05` (5) | `T3-01`, `T3-02` | `T4-01`, `T4-08`, `T4-10` | Python/Cargo (`checks/`) |
| **F2** Core Models/Errors/Events | `T1-F2-01..05` (5) | `T2-F2-01..05` (5) | `T3-03`, `T3-04` | `T4-03`, `T4-08` | Rust (`core_models_e2e`) |
| **F3** Domain Service Boundaries | `T1-F3-01..05` (5) | `T2-F3-01..05` (5) | `T3-01`, `T3-10` | `T4-08`, `T4-10` | Python + Rust (`domains_tls_e2e`) |
| **F4** Structured Logging (`tracing`) | `T1-F4-01..05` (5) | `T2-F4-01..05` (5) | `T3-04..07` | `T4-01`, `T4-02`, `T4-08` | Rust (`logging_bridge_e2e`) |
| **F5** Async-to-UI Bridge (`tokio`↔`rune`) | `T1-F5-01..05` (5) | `T2-F5-01..05` (5) | `T3-02`, `T3-03`, `T3-05` | `T4-01`, `T4-03`, `T4-08` | Rust (`logging_bridge_e2e`) |
| **F6** Linux Toolchain (`devenv.nix`) | `T1-F6-01..05` (5) | `T2-F6-01..05` (5) | `T3-08` | `T4-10` | Python/Cargo (`checks/`) |
| **F7** MinGW Cross & `rustls` `aws-lc-rs` | `T1-F7-01..05` (5) | `T2-F7-01..05` (5) | `T3-08`, `T3-09`, `T3-10` | `T4-10` | Python + Rust (`domains_tls_e2e`) |
| **F8** GitHub Actions CI | `T1-F8-01..05` (5) | `T2-F8-01..05` (5) | `T3-09` | `T4-10` | Python/Cargo (`checks/`) |
| **F9** Cross-Platform `AppPaths` | `T1-F9-01..05` (5) | `T2-F9-01..05` (5) | `T3-11`, `T3-12` | `T4-01`, `T4-02`, `T4-04..09` | Rust (`paths_storage_e2e`) |
| **F10** Atomic Storage & `0600` Perms | `T1-F10-01..05` (5) | `T2-F10-01..05` (5) | `T3-11`, `T3-13`, `T3-19` | `T4-01..07`, `T4-09` | Rust (`paths_storage_e2e`) |
| **F11** Versioned Models & Migration | `T1-F11-01..05` (5) | `T2-F11-01..05` (5) | `T3-13..16` | `T4-01`, `T4-05`, `T4-07` | Rust (`migration_bookmarks_e2e`) |
| **F12** Server Bookmarks Store | `T1-F12-01..05` (5) | `T2-F12-01..05` (5) | `T3-06`, `T3-14`, `T3-17`, `T3-18` | `T4-02`, `T4-04`, `T4-06`, `T4-07`, `T4-09` | Rust (`migration_bookmarks_e2e`) |
| **F13** TOFU Server Certs Store | `T1-F13-01..05` (5) | `T2-F13-01..05` (5) | `T3-19` | `T4-02`, `T4-03`, `T4-09` | Rust (`tofu_identities_e2e`) |
| **F14** Client Identities & Certs | `T1-F14-01..05` (5) | `T2-F14-01..05` (5) | `T3-07`, `T3-12`, `T3-17` | `T4-02`, `T4-06`, `T4-09` | Rust (`tofu_identities_e2e`) |
| **F15** Audio, PTT/VAD & DSP Settings | `T1-F15-01..05` (5) | `T2-F15-01..05` (5) | `T3-15`, `T3-20` | `T4-01`, `T4-04`, `T4-07` | Rust (`settings_overrides_e2e`) |
| **F16** Per-User Local Overrides | `T1-F16-01..05` (5) | `T2-F16-01..05` (5) | `T3-18`, `T3-20` | `T4-04`, `T4-06` | Rust (`settings_overrides_e2e`) |
| **F17** VDO.ninja, UI & `ConfigStore` | `T1-F17-01..05` (5) | `T2-F17-01..05` (5) | `T3-16` | `T4-01`, `T4-05`, `T4-07` | Rust (`settings_overrides_e2e`) |
| **Totals** | **85** (`>= 85`) | **85** (`>= 85`) | **20** (`>= 17`) | **10** (`>= 9`) | **200 total E2E tests** |

---

## 4. Progressive Testability & Implementation Coordination

1. **Wave 2 (Parallel with M1–M5):**
   - **E2E-M1** delivers `e2e_tests/run_e2e.sh`, `e2e_tests/.gitignore`, `e2e_tests/checks/*` (immediately runnable via `--structural-only` and self-tested via `python3 -m unittest` on isolated fixtures).
   - **E2E-M2** & **E2E-M3** author the complete Rust Tier 1–4 E2E suite (`e2e_tests/tests/*`) cleanly against `PROJECT.md § Interface Contracts` using thin adapters (`support_core/mod.rs`, `support_app/mod.rs`).
2. **Wave 3 (Post-M1–M4 API Landing Sync & Final Verification):**
   - Once M1–M4 land in `crates/`, coordinate with Project Orchestrator (`10b5dd5d646855253338c27024dd5169`), reconcile any unpinned CRUD/struct names in `support_core/mod.rs`/`support_app/mod.rs` and `e2e_tests/Cargo.toml`, execute full `e2e_tests/run_e2e.sh --all`, run the full `2 Reviewers + 2 Challengers + 1 Forensic Auditor` verification gate, and publish `TEST_READY.md`.
