"""Tier 1 mutation self-checks (4 tests)."""

from __future__ import annotations

import shutil
import sys
import tempfile
import unittest
from pathlib import Path

_E2E_DIR = Path(__file__).resolve().parent.parent
if str(_E2E_DIR) not in sys.path:
    sys.path.insert(0, str(_E2E_DIR))

from checks import get_check_map  # noqa: E402
from checks.common import RUNE_PINNED_REV  # noqa: E402
from checks.self_check_helpers import FixtureTestCase  # noqa: E402


class Tier1SelfChecksTestSuite(FixtureTestCase):
    def test_02_f1_tier1_mutations(self) -> None:
        # T1-F1-01: resolver = "2" & missing exclude
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "Cargo.toml").read_text(encoding="utf-8").replace('resolver = "3"', 'resolver = "2"')
            (r / "Cargo.toml").write_text(ct, encoding="utf-8")
            self._assert_check_fails(r, "T1-F1-01")

        # T1-F1-02: legacy root src/ present
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "src").mkdir()
            (r / "src" / "main.rs").write_text("fn main() {}\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F1-02")

        # T1-F1-03: rune leaked into emumble-core
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-core" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-core" / "Cargo.toml").write_text(ct + "\n[dependencies]\nrune.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F1-03")

        # T1-F1-04: wrong Cargo.lock rune rev
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lk = (r / "Cargo.lock").read_text(encoding="utf-8").replace(RUNE_PINNED_REV, "0000000000000000000000000000000000000000")
            (r / "Cargo.lock").write_text(lk, encoding="utf-8")
            self._assert_check_fails(r, "T1-F1-04")

        # T1-F1-04: rune native-file-dialog feature disabled
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "Cargo.toml").read_text(encoding="utf-8").replace(', features = ["native-file-dialog"]', "")
            (r / "Cargo.toml").write_text(ct, encoding="utf-8")
            self._assert_check_fails(r, "T1-F1-04")

        # T1-F1-05: unformatted file
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "crates" / "emumble-core" / "src" / "lib.rs").write_text("pub fn   bad_fmt(  ) -> i32 {   1 }\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F1-05")

    def test_03_f3_tier1_mutations(self) -> None:
        # T1-F3-01: sibling dep emumble-mumble -> emumble-audio
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-mumble" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-mumble" / "Cargo.toml").write_text(ct + "emumble-audio.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F3-01")

        # T1-F3-02: failing unit test in emumble-audio
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-audio" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + "\n#[cfg(test)] mod t { #[test] fn fail() { panic!(\"boom\"); } }\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F3-02")

        # T1-F3-03: broken compile in emumble-media breaks cargo doc
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-media" / "src" / "lib.rs"
            lib.write_text("pub fn broken( -> {}\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F3-03")

        # T1-F3-05: clippy warning (-D warnings) in emumble-vdo
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-vdo" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + "\npub fn warn_me(x: bool) -> bool { if x == true { true } else { false } }\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F3-05")

    def test_04_f6_f7_tier1_mutations(self) -> None:
        # T1-F6-01: ffmpeg commented out
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace("ffmpeg.dev", "# ffmpeg.dev")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T1-F6-01")

        # T1-F6-02: libpulseaudio removed from packages (kept only in linuxRuntimeLibs)
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8")
            head, tail = nix.split("packages = with pkgs; [", 1)
            tail = tail.replace("libpulseaudio", "", 1)
            (r / "devenv.nix").write_text(head + "packages = with pkgs; [" + tail, encoding="utf-8")
            self._assert_check_fails(r, "T1-F6-02")

        # T1-F6-03: missing xorg.libXcomposite in packages
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace("xorg.libXcomposite", "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T1-F6-03")

        # T1-F6-04: missing LIBCLANG_PATH
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace('LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";', "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T1-F6-04")

        # T1-F6-05: broken cargo check on x86_64-unknown-linux-gnu
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "crates" / "emumble-core" / "src" / "lib.rs").write_text("pub fn bad() { let x: i32 = \"nope\"; }\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F6-05")

        # T1-F7-01: wrong linker in .cargo/config.toml
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / ".cargo" / "config.toml").write_text('[target.x86_64-pc-windows-gnu]\nlinker = "gcc"\nar = "ar"\n', encoding="utf-8")
            self._assert_check_fails(r, "T1-F7-01")

        # T1-F7-02: missing nasm & AWS_LC_SYS_PREBUILT_NASM
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8")
            nix = nix.replace("    nasm\n", "").replace('    AWS_LC_SYS_PREBUILT_NASM = "1";\n', "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T1-F7-02")

        # T1-F7-03: missing FFMPEG_DIR
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace('    FFMPEG_DIR = "/opt/ffmpeg-mingw";\n', "")
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T1-F7-03")

        # T1-F7-04 & T2-F7-01: active ring feature on rustls
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "Cargo.toml").read_text(encoding="utf-8").replace('"tls12"]', '"tls12", "ring"]')
            (r / "Cargo.toml").write_text(ct, encoding="utf-8")
            self._assert_check_fails(r, "T1-F7-04")
            self._assert_check_fails(r, "T2-F7-01")

    def test_05_f8_tier1_mutations_and_no_ruby_path(self) -> None:
        # T1-F8-01 passes even when ruby is absent from PATH!
        no_ruby_bin = Path(self._tmpdir.name) / "no_ruby_bin"
        no_ruby_bin.mkdir(exist_ok=True)
        for tool in ("cargo", "rustc", "timeout"):
            found = shutil.which(tool)
            if found:
                dst = no_ruby_bin / tool
                if not dst.exists():
                    dst.symlink_to(found)
        res_no_ruby = get_check_map()["T1-F8-01"][1](
            self._ctx(extra_env={"PATH": str(no_ruby_bin)})
        )
        self.assertEqual(res_no_ruby.status, "PASS")

        # T1-F8-01 fails on invalid YAML (tested BOTH with ruby absent and normal PATH)
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / ".github" / "workflows" / "ci.yml").write_text("name: CI\n\tbad_tab: true\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F8-01", extra_env={"PATH": str(no_ruby_bin)})
            self._assert_check_fails(r, "T1-F8-01")

        # T1-F8-02: missing pull_request trigger
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace("  pull_request:\n", "")
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T1-F8-02")

        # T1-F8-03: missing cargo fmt --check
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ci = (r / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8").replace("cargo fmt --all -- --check", "echo skipped")
            (r / ".github" / "workflows" / "ci.yml").write_text(ci, encoding="utf-8")
            self._assert_check_fails(r, "T1-F8-03")

        # T1-F8-04: missing Windows job, plus verify strategy.matrix form passes!
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            matrix_ci = """name: CI
on: [push, pull_request]
jobs:
  check:
    runs-on: ubuntu-latest
    strategy:
      matrix:
        target: [x86_64-unknown-linux-gnu, x86_64-pc-windows-gnu]
    steps:
      - uses: actions/checkout@v4
      - run: cargo fmt --all --check
      - run: cargo clippy --workspace --all-targets -- -D warnings
      - run: cargo test --workspace
      - run: sudo apt-get install -y gcc-mingw-w64-x86-64 nasm && rustup target add ${{ matrix.target }}
      - run: cargo check --workspace --target ${{ matrix.target }}
"""
            (r / ".github" / "workflows" / "ci.yml").write_text(matrix_ci, encoding="utf-8")
            self.assertEqual(get_check_map()["T1-F8-04"][1](self._ctx(r)).status, "PASS")
            self.assertEqual(get_check_map()["T2-F8-03"][1](self._ctx(r)).status, "PASS")

            no_win_ci = matrix_ci.replace(", x86_64-pc-windows-gnu", "")
            (r / ".github" / "workflows" / "ci.yml").write_text(no_win_ci, encoding="utf-8")
            self._assert_check_fails(r, "T1-F8-04")

        # T1-F8-05: failing workspace test
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            lib = r / "crates" / "emumble-core" / "src" / "lib.rs"
            lib.write_text(lib.read_text(encoding="utf-8") + "\n#[cfg(test)] mod t2 { #[test] fn bad() { panic!(\"x\"); } }\n", encoding="utf-8")
            self._assert_check_fails(r, "T1-F8-05")


if __name__ == "__main__":
    unittest.main()
