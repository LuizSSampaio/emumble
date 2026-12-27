"""Compliant repository fixture writer for self-check suites."""

from __future__ import annotations

import json
from pathlib import Path

from .compliant_crates import write_workspace_crates
from .templates import (
    COMPLIANT_CARGO_CONFIG,
    COMPLIANT_CI_YML,
    COMPLIANT_DEVENV_LOCK,
    COMPLIANT_DEVENV_NIX,
    COMPLIANT_DEVENV_YAML,
)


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
rune = { git = "https://github.com/anomalyco/rune", features = ["native-file-dialog"] }
rustls = { version = "0.23", default-features = false, features = ["aws_lc_rs", "logging", "std", "tls12"] }
""",
        encoding="utf-8",
    )

    write_workspace_crates(repo_root)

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
