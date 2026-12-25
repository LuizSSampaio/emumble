"""Tier 3, Tier 4, and run_e2e.sh CLI self-checks (2 tests)."""

from __future__ import annotations

import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

_E2E_DIR = Path(__file__).resolve().parent.parent
if str(_E2E_DIR) not in sys.path:
    sys.path.insert(0, str(_E2E_DIR))

from checks import get_check_map, get_registered_ids  # noqa: E402
from checks.self_check_helpers import E2E_DIR, FixtureTestCase  # noqa: E402


class Tier34SelfChecksTestSuite(FixtureTestCase):
    def test_08_tier3_and_tier4_mutations(self) -> None:
        # T3-01: sibling crate violation
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            ct = (r / "crates" / "emumble-audio" / "Cargo.toml").read_text(encoding="utf-8")
            (r / "crates" / "emumble-audio" / "Cargo.toml").write_text(ct + "emumble-mumble.workspace = true\n", encoding="utf-8")
            self._assert_check_fails(r, "T3-01")

        # T3-08: duplicate conflicting FFMPEG_DIR in devenv.nix env
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            nix = (r / "devenv.nix").read_text(encoding="utf-8").replace(
                '    FFMPEG_DIR = "/opt/ffmpeg-mingw";',
                '    FFMPEG_DIR = "/opt/ffmpeg-mingw";\n    FFMPEG_DIR = "/opt/other";',
            )
            (r / "devenv.nix").write_text(nix, encoding="utf-8")
            self._assert_check_fails(r, "T3-08")

        # T3-09: misaligned .cargo/config.toml & ci.yml
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / ".cargo" / "config.toml").write_text(
                '[target.x86_64-pc-windows-gnu]\nlinker = "/nix/store/bad/gcc"\nar = "x86_64-w64-mingw32-ar"\n',
                encoding="utf-8",
            )
            self._assert_check_fails(r, "T3-09")

        # T4-10: non-zero exit on --help causes FAIL + transparent non-short-circuiting details
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            main_rs = r / "crates" / "emumble-app" / "src" / "main.rs"
            main_rs.write_text(
                main_rs.read_text(encoding="utf-8").replace(
                    'eprintln!("usage: emumble [OPTIONS]");\n                process::exit(0);',
                    'eprintln!("usage failed");\n                process::exit(2);',
                ),
                encoding="utf-8",
            )
            res = get_check_map()["T4-10"][1](self._ctx(r))
            self.assertEqual(res.status, "FAIL")
            self.assertIn("emumble-help", res.details)
            self.assertIn("emumble-tree", res.details)
            self.assertIn("emumble-snap", res.details)

        # T4-10: missing ci.yml still runs cargo checks/binary smoke without short-circuiting
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / ".github" / "workflows" / "ci.yml").unlink()
            res = get_check_map()["T4-10"][1](self._ctx(r))
            self.assertEqual(res.status, "FAIL")
            self.assertIn("T3-09", res.details)
            self.assertIn("emumble-build", res.details)

    def test_09_run_e2e_cli_and_strict_env(self) -> None:
        runner = E2E_DIR / "run_e2e.sh"

        # --help -> exit 0
        h = subprocess.run([str(runner), "--help"], capture_output=True, text=True, check=False)
        self.assertEqual(h.returncode, 0, h.stderr)
        self.assertIn("--structural-only", h.stdout)

        # --list -> exit 0 and lists all 49 checks
        lst = subprocess.run([str(runner), "--list"], capture_output=True, text=True, check=False)
        self.assertEqual(lst.returncode, 0, lst.stderr)
        for cid in get_registered_ids():
            self.assertIn(cid, lst.stdout)

        # unknown flag -> exit 2
        bad = subprocess.run([str(runner), "--bogus-flag"], capture_output=True, text=True, check=False)
        self.assertEqual(bad.returncode, 2)

        # --structural-only on compliant fixture with E2E_STRICT_ENV=0 -> exit 0
        env_ok = dict(self._base_env)
        env_ok["EMUMBLE_REPO_ROOT"] = str(self._compliant_repo)
        env_ok["E2E_STRICT_ENV"] = "0"
        st = subprocess.run([str(runner), "--structural-only"], env=env_ok, capture_output=True, text=True, check=False)
        self.assertEqual(st.returncode, 0, st.stdout + "\n" + st.stderr)
        for cid in get_registered_ids():
            self.assertIn(f"[PASS] {cid} ", st.stdout)
        env_pass = sum(
            1
            for tag in ("ENV-MINGW", "ENV-NIX", "ENV-SHELLCHECK", "ENV-YAMLLINT")
            if f"[PASS] {tag}:" in st.stdout
        )
        self.assertIn(f"SUMMARY: PASS={49 + env_pass} FAIL=0", st.stdout)

        # --tier 1 WITHOUT --structural-only on compliant fixture executes e2e_t1_smoke and passes
        env_t1 = dict(env_ok)
        t1 = subprocess.run([str(runner), "--tier", "1"], env=env_t1, capture_output=True, text=True, check=False)
        self.assertEqual(t1.returncode, 0, t1.stdout + "\n" + t1.stderr)
        self.assertIn("[PASS] RUST-E2E-T1:", t1.stdout)

        # Missing e2e_tests/Cargo.toml WITHOUT --structural-only MUST explicitly FAIL
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "e2e_tests" / "Cargo.toml").unlink()
            env_miss = dict(self._base_env)
            env_miss["EMUMBLE_REPO_ROOT"] = str(r)
            env_miss["E2E_STRICT_ENV"] = "0"
            res_miss = subprocess.run([str(runner), "--tier", "2"], env=env_miss, capture_output=True, text=True, check=False)
            self.assertNotEqual(res_miss.returncode, 0)
            self.assertIn("[FAIL] RUST-E2E-T2:", res_miss.stdout)

        # Vacuous filter (0 matching e2e_t2_ tests) MUST FAIL
        with tempfile.TemporaryDirectory() as tmp:
            r = self._copy_repo_without_target(Path(tmp) / "repo")
            (r / "e2e_tests" / "tests" / "smoke.rs").write_text("#[test]\nfn unrelated_name() {}\n", encoding="utf-8")
            env_vac = dict(self._base_env)
            env_vac["EMUMBLE_REPO_ROOT"] = str(r)
            env_vac["E2E_STRICT_ENV"] = "0"
            res_vac = subprocess.run([str(runner), "--tier", "2"], env=env_vac, capture_output=True, text=True, check=False)
            self.assertNotEqual(res_vac.returncode, 0)
            self.assertIn("0 Rust tests passed", res_vac.stdout)

        # E2E_STRICT_ENV=1 promotes skipped ENV-* probe on PATH missing external tools to FAIL
        minimal_bin = Path(self._tmpdir.name) / "minimal_bin"
        minimal_bin.mkdir(exist_ok=True)
        for tool in ("bash", "python3", "cargo", "rustc", "rustfmt", "grep", "cat", "rm", "mkdir", "mktemp", "dirname", "pwd", "uname"):
            found = shutil.which(tool)
            if found:
                dst = minimal_bin / tool
                if not dst.exists():
                    dst.symlink_to(found)
        env_strict = dict(self._base_env)
        env_strict["EMUMBLE_REPO_ROOT"] = str(self._compliant_repo)
        env_strict["E2E_STRICT_ENV"] = "1"
        env_strict["PATH"] = str(minimal_bin)
        res_strict = subprocess.run(
            [str(runner), "--tier", "2", "--structural-only"],
            env=env_strict,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertNotEqual(res_strict.returncode, 0)
        self.assertIn("[strict-env]", res_strict.stdout)


if __name__ == "__main__":
    unittest.main()
