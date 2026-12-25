"""Tier 2 mutation self-checks (2 tests)."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

_E2E_DIR = Path(__file__).resolve().parent.parent
if str(_E2E_DIR) not in sys.path:
    sys.path.insert(0, str(_E2E_DIR))

from checks import get_check_map  # noqa: E402
from checks.self_check_helpers import COMPLIANT_DEVENV_YAML, FixtureTestCase  # noqa: E402


class Tier2SelfChecksTestSuite(FixtureTestCase):
    def test_06_tier2_f1_f3_mutations(self) -> None:
        # T2-F1-01: BOTH normal cycle (cargo metadata rc=101) AND dev-deps cycle (cargo metadata rc=0 + DFS)
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-core" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-core" / "Cargo.toml").write_text(ct + "\n[dependencies]\nemumble-mumble.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-01")

        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-core" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-core" / "Cargo.toml").write_text(ct + "\n[dev-dependencies]\nemumble-mumble.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-01")

        # T2-F1-02: rune leaked into emumble-vdo
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-vdo" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-vdo" / "Cargo.toml").write_text(ct + "rune.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-02")

        # T2-F1-03: std::env::set_var in crates/
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-core" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + '\n#[cfg(test)] mod s { #[test] fn bad() { unsafe { std::env::set_var("A", "B"); } } }\n', encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-03")

        # T2-F1-04: missing e2e_tests/Cargo.toml (SKIP when structural_only, FAIL when strict_env or not structural_only) & missing [workspace]
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "e2e_tests" / "Cargo.toml").unlink()
            res_skip = get_check_map()["T2-F1-04"][1](self._ctx(r, structural_only=True, strict_env=False))
            self.assertEqual(res_skip.status, "SKIP")
            self._assert_check_fails(r, "T2-F1-04", structural_only=True, strict_env=True)
            self._assert_check_fails(r, "T2-F1-04", structural_only=False, strict_env=False)

            (r / "e2e_tests" / "Cargo.toml").write_text('[package]\nname = "x"\nversion = "0.1.0"\nedition = "2024"\n', encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-04")

        # T2-F1-05: rustls leaked into emumble-core
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-core" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-core" / "Cargo.toml").write_text(ct + "\n[dependencies]\nrustls.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F1-05")

        # T2-F3-01: todo!() in runtime domain code
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-vdo" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + "\npub fn pending() { todo!() }\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F3-01")

        # T2-F3-02: ungated unsafe and ungated extern "C"
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-audio" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + "\npub fn bad_unsafe() { unsafe { let _x = 1; } }\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F3-02")

        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-media" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + '\nunsafe extern "C" { fn native_call(); }\n', encoding="utf-8")
            self._assert_check_fails(r, "T2-F3-02")

        # T2-F3-04: broken isolated domain crate check
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "crates" / "emumble-media" / "src" / "lib.rs").write_text("pub fn bad() { let x: u32 = true; }\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F3-04")

    def test_07_tier2_f6_f7_f8_mutations(self) -> None:
        # T2-F6-01: unbalanced Nix delimiter / unclosed '' string
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "devenv.nix").write_text("{ pkgs, ... }: {\n  packages = [\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F6-01")

        # T2-F6-02: missing clippy in components
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace('      "clippy"\n', "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T2-F6-02")

        # T2-F6-03: missing libpulseaudio in linuxRuntimeLibs
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace("libpulseaudio", "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T2-F6-03")

        # T2-F6-04: enterTest missing nasm
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace("    nasm --version\n", "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T2-F6-04")

        # T2-F6-05: broken devenv.yaml / devenv.lock input mismatch
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "devenv.yaml").write_text(COMPLIANT_DEVENV_YAML + "  missing-input:\n    url: github:foo/bar\n", encoding="utf-8")
            self._assert_check_fails(r, "T2-F6-05")

        # T2-F7-02: missing default-features = false on rustls
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "Cargo.toml").read_text(encoding="utf-8").replace("default-features = false, ", "")
            (r / "Cargo.toml").write_text(ct, encoding="utf-8")
            self._assert_check_fails(r, "T2-F7-02")

        # T2-F7-04: /nix/store/ path in .cargo/config.toml
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / ".cargo" / "config.toml").write_text(
                '[target.x86_64-pc-windows-gnu]\nlinker = "/nix/store/1234-mingw/bin/x86_64-w64-mingw32-gcc"\nar = "x86_64-w64-mingw32-ar"\n',
                encoding="utf-8",
            )
            self._assert_check_fails(r, "T2-F7-04")

        # T2-F7-05: missing build-windows script
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace("build-windows.exec", "other.exec")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T2-F7-05")

        # T2-F8-01: job missing runs-on
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace("    runs-on: ubuntu-latest\n", "", 1)
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-01")

        # T2-F8-02: continue-on-error: true AND || true
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace(
                "      - name: Clippy\n",
                "      - name: Clippy\n        continue-on-error: true\n",
            )
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-02")

        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace(
                "cargo test --workspace",
                "cargo test --workspace || true",
            )
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-02")

        # T2-F8-03: Windows cross job missing nasm / AWS_LC_SYS_PREBUILT_NASM
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
            ci = ci.replace('      AWS_LC_SYS_PREBUILT_NASM: "1"\n', "").replace("gcc-mingw-w64-x86-64 nasm", "gcc-mingw-w64-x86-64")
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-03")

        # T2-F8-04: -A warnings / missing -D warnings
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace("-D warnings", "-A warnings")
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-04")

        # T2-F8-05: cargo test omitting --workspace
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace("cargo test --workspace", "cargo test")
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T2-F8-05")


if __name__ == "__main__":
    unittest.main()
