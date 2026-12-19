# E2E Test Suite Ready — `LuizSSampaio/emumble` (Phase 1)

**Status:** Verified passing live via `./e2e_tests/run_e2e.sh` (`SUMMARY: PASS=54 FAIL=0 SKIP=3`; all `49` Python structural checks, `151` Rust E2E tests, and `ENV-MINGW` passed; `ENV-NIX`, `ENV-SHELLCHECK`, and `ENV-YAMLLINT` skipped due to absent host binaries).

---

## 1. Suite Totals (`200` Planned Invariants)

| Layer | Tier 1 | Tier 2 | Tier 3 | Tier 4 | Total |
|---|---:|---:|---:|---:|---:|
| **Python structural / toolchain / CI checks** (`e2e_tests/checks/`) | `23` | `22` | `3` | `1` | **`49`** |
| **Rust opaque-box integration tests** (`e2e_tests/tests/`) | `62` | `63` | `17` | `9` | **`151`** |
| **Combined Total** | **`85`** | **`85`** | **`20`** | **`10`** | **`200`** |

- Tier filters in Cargo match exact test name prefixes: `e2e_t1_`, `e2e_t2_`, `e2e_t3_`, `e2e_t4_`.
- All `151` Rust test names are unique; zero `#[ignore]`, zero `todo!`/`unimplemented!`, and zero process-global environment mutations (`std::env::set_var` / `remove_var`).

---

## 2. File Layout (`e2e_tests/`)

```text
e2e_tests/
├── .gitignore                              # Ignores /target, __pycache__/, *.py[cod]
├── Cargo.toml                              # Standalone [workspace] (resolver = "3"), emumble-e2e-tests
├── run_e2e.sh                              # Runner CLI: --tier 1..4 | --all | --structural-only | --list | --help
├── checks/                                 # 49 Python 3 stdlib structural, toolchain, CI & CLI checks
│   ├── __init__.py
│   ├── common.py
│   ├── tier1_structural.py
│   ├── tier2_structural.py
│   ├── tier3_structural.py
│   ├── tier4_structural.py
│   └── test_self_checks.py
└── tests/                                  # 151 Rust opaque-box integration tests (edition = "2024")
    ├── support_core/mod.rs                 # emumble-core adapter + dynamic TOML/JSON disk helpers
    ├── support_app/mod.rs                  # emumble-app / domain stubs / TLS / ConfigStore / Rune adapter
    ├── core_models_e2e.rs                  # 10 tests (F2: 5 T1 + 5 T2)
    ├── paths_storage_e2e.rs                # 20 tests (F9, F10: 10 T1 + 10 T2)
    ├── migration_bookmarks_e2e.rs          # 20 tests (F11, F12: 10 T1 + 10 T2)
    ├── tofu_identities_e2e.rs              # 20 tests (F13, F14: 10 T1 + 10 T2)
    ├── settings_overrides_e2e.rs           # 30 tests (F15, F16, F17: 15 T1 + 15 T2)
    ├── tier3_core_pairs_e2e.rs             # 10 tests (T3-11..T3-20)
    ├── domains_tls_e2e.rs                  #  5 tests (F3, F7: 2 T1 + 3 T2)
    ├── logging_bridge_e2e.rs               # 20 tests (F4, F5: 10 T1 + 10 T2)
    ├── tier3_platform_pairs_e2e.rs         #  7 tests (T3-02..T3-07, T3-10)
    └── tier4_workflows_e2e.rs              #  9 tests (T4-01..T4-09)
```

---

## 3. Standalone Workspace Dependencies (`e2e_tests/Cargo.toml`)

- Independent `[workspace]` (`resolver = "3"`) matching root `Cargo.toml`'s `exclude = ["e2e_tests"]`.
- Path dev-dependencies: `emumble-core`, `emumble-mumble`, `emumble-audio`, `emumble-media`, `emumble-vdo`, `emumble-app`.
- Direct dev-dependencies (all actively used, zero extraneous crates):
  - `rune` pinned to `rev = "974a6c17c2a99c0d04e817ebe3fb7d29394bd37b"`
  - `rustls = "0.23"` (`default-features = false`, `features = ["aws_lc_rs", "logging", "std", "tls12"]`)
  - `serde_json = "1"`, `sha1 = "0.10"`, `sha2 = "0.10"`, `tempfile = "3"`, `tokio = "1"` (`rt-multi-thread`, `macros`, `sync`, `time`), `toml = "0.8"`, `tracing = "0.1"`, `tracing-subscriber = "0.3"` (`env-filter`, `fmt`).
- Note: `e2e_tests/.gitignore` ignores `/target`, `__pycache__/`, and `*.py[cod]`. `e2e_tests/Cargo.lock` will be generated inside `e2e_tests/` on the first Cargo invocation and kept separate from the root `Cargo.lock`.

---

## 4. How to Run (Step 3, after M6 Completes)

```bash
# Run full 200-invariant suite across Tiers 1 -> 4
./e2e_tests/run_e2e.sh --all

# Run a single tier (Python structural checks + matching Cargo filter)
./e2e_tests/run_e2e.sh --tier 1
./e2e_tests/run_e2e.sh --tier 2
./e2e_tests/run_e2e.sh --tier 3
./e2e_tests/run_e2e.sh --tier 4

# List registered structural checks, Cargo filters, and conditional probes
./e2e_tests/run_e2e.sh --list

# Run structural checks only (no Rust E2E compile)
./e2e_tests/run_e2e.sh --structural-only

# Strict environment mode (promotes absent cross-compile/external tools to FAIL)
E2E_STRICT_ENV=1 ./e2e_tests/run_e2e.sh --all
```

---

## 5. Verification Notes

- **Unix permissions on `identities.toml`:** `ConfigStore::save_identities` in `crates/emumble-core/src/store.rs:109` was hardened to `FileSensitivity::Secret` (`0o600` on Unix), matching `e2e_t1_f14_03_managed_identity_unix_0600_perms` and `e2e_t3_11_paths_and_atomic_storage_routing_perms`.
- **Live E2E run:** `./e2e_tests/run_e2e.sh` exited `0` (`SUMMARY: PASS=54 FAIL=0 SKIP=3`): `49/49` Python structural checks, `151/151` Rust E2E tests (`T1`: `62`, `T2`: `63`, `T3`: `17`, `T4`: `9`), and `ENV-MINGW` passed; `ENV-NIX`, `ENV-SHELLCHECK`, and `ENV-YAMLLINT` skipped because those CLI binaries are not installed in this VM.
