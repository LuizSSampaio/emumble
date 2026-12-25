# Repository Agent Rules

## Mandatory Small-File Policy

**Large files are prohibited in this repository.** Every hand-written source, test, script, config, and documentation file must stay small, focused, and easy to review.

### Hard Limits
- **Maximum file length:** **300 lines** per file (measured by newline/line count, enforced by `scripts/check_file_sizes.py` and CI).
- **Target length:** **80–250 lines** per file. Split before approaching the 300-line ceiling rather than squeezing code onto fewer lines.
- **Applies to:** `.rs`, `.py`, `.sh`, `.nix`, `.toml`, `.yml`, `.yaml`, and `.md` files.
- **Exempt:** `README.md`, generated lockfiles (`Cargo.lock`, `devenv.lock`), build outputs (`target/`), `.git/`, and local scratch state (`.agents/`).

### How to Structure Code
1. **Split by responsibility**, not arbitrarily by line number:
   - Rust modules: turn `foo.rs` into `foo.rs` (module root / re-exports) + `foo/<concern>.rs` submodules, or `foo/mod.rs` + `foo/<concern>.rs`. Preserve public APIs with `pub use`.
   - Rust unit tests: put `#[cfg(test)]` suites in sibling `tests.rs` (or `tests/<topic>.rs`) files rather than growing implementation files past 300 lines.
   - Rust integration tests: use `tests/<suite>/main.rs` as a slim entrypoint with `tests/<suite>/*.rs` submodules so Cargo keeps one test binary per suite without `#[path]` attributes.
   - Python packages: turn large modules into packages (`<pkg>/__init__.py` re-exporting the public surface + focused `<pkg>/<concern>.py` modules).
   - Shell scripts: keep entrypoints thin and `source` focused helper scripts from a sibling `scripts/` directory.
2. **Do not game the limit:** Never collapse multi-line code into unreadable one-liners, remove helpful comments/docstrings, strip test coverage, or disable checks to fit under 300 lines.
3. **Never add new code directly to a file near the limit:** If your change would push a file over 300 lines, split it into smaller cohesive files in the same change.

### Verification Before Finishing
- Run `python3 -B scripts/check_file_sizes.py` and confirm it exits `0` with zero violations.
- Run standard workspace checks (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --locked`, and `./e2e_tests/run_e2e.sh` when touching relevant areas).
