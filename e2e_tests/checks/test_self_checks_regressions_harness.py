"""Harness regression tests D1-D6 (1 test)."""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

_E2E_DIR = Path(__file__).resolve().parent.parent
if str(_E2E_DIR) not in sys.path:
    sys.path.insert(0, str(_E2E_DIR))

from checks.common import CheckContext  # noqa: E402
from checks.self_check_helpers import (  # noqa: E402
    COMPLIANT_APP_MAIN_RS,
    E2E_DIR,
    RegressionTestCase,
    _build_vendor_and_cargo_home,
    _generate_lockfile_with_pinned_rune,
    _write_compliant_repo,
)


class HarnessRegressionsTestSuite(RegressionTestCase):
    """Regression coverage for Challenger Harness D1-D6."""

    def test_harness_d1_d2_d3_d4_d5_d6(self) -> None:
        from checks.common import run_cmd
        from checks import tier1_structural, tier2_structural, tier4_structural

        runner = E2E_DIR / "run_e2e.sh"

        # D5: run_cmd replaces invalid UTF-8 without raising UnicodeDecodeError
        with tempfile.TemporaryDirectory() as tmp:
            res = run_cmd(
                [sys.executable, "-c", "import sys; sys.stdout.buffer.write(b'\\xff\\xfeok\\n')"],
                cwd=Path(tmp),
                timeout=5.0,
            )
            self.assertEqual(res.returncode, 0)
            self.assertIn("ok", res.stdout)

        # D2 & D3 & D4 on run_e2e.sh
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            cargo_home = _build_vendor_and_cargo_home(tmp_path)
            repo = tmp_path / "repo"
            _write_compliant_repo(repo)
            env_base = dict(os.environ)
            env_base["CARGO_HOME"] = str(cargo_home)
            env_base["EMUMBLE_REPO_ROOT"] = str(repo)
            _generate_lockfile_with_pinned_rune(repo, env_base)

            # D2: build.rs cargo:warning=test result: ok. 1 passed; spoof must FAIL
            (repo / "e2e_tests" / "build.rs").write_text(
                'fn main() { println!("cargo:warning=test result: ok. 1 passed; 0 failed;"); }\n',
                encoding="utf-8",
            )
            (repo / "e2e_tests" / "tests" / "smoke.rs").write_text("#[test]\nfn unrelated() {}\n", encoding="utf-8")
            d2 = subprocess.run([str(runner), "--tier", "1"], env=env_base, capture_output=True, text=True, check=False)
            self.assertNotEqual(d2.returncode, 0)
            self.assertIn("0 Rust tests passed", d2.stdout)

            # D3: fake failing devenv with missing devenv.nix (no nix-instantiate) must FAIL ENV-NIX
            fake_bin = tmp_path / "fake_devenv_bin"
            fake_bin.mkdir()
            for tool in ("bash", "python3", "cargo", "rustc", "rustfmt", "grep", "cat", "rm", "mkdir", "mktemp", "dirname", "pwd", "uname", "head"):
                found = shutil.which(tool)
                if found:
                    (fake_bin / tool).symlink_to(found)
            fake_devenv = fake_bin / "devenv"
            fake_devenv.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
            fake_devenv.chmod(0o755)
            repo_no_nix = tmp_path / "repo_no_nix"
            shutil.copytree(repo, repo_no_nix)
            (repo_no_nix / "devenv.nix").unlink()
            env_d3 = dict(env_base)
            env_d3["EMUMBLE_REPO_ROOT"] = str(repo_no_nix)
            env_d3["PATH"] = str(fake_bin)
            d3 = subprocess.run([str(runner), "--tier", "2", "--structural-only"], env=env_d3, capture_output=True, text=True, check=False)
            self.assertIn("[FAIL] ENV-NIX:", d3.stdout)

            # D4: AWS_LC_SYS_PREBUILT_NASM=true enables ENV-MINGW without nasm on PATH
            mingw_bin = tmp_path / "mingw_bin"
            mingw_bin.mkdir()
            for tool in ("bash", "python3", "grep", "cat", "rm", "mkdir", "mktemp", "dirname", "pwd", "uname", "head"):
                found = shutil.which(tool)
                if found:
                    (mingw_bin / tool).symlink_to(found)
            for fake_name, body in (
                ("rustup", '#!/bin/sh\necho "x86_64-pc-windows-gnu"\n'),
                ("x86_64-w64-mingw32-gcc", "#!/bin/sh\nexit 0\n"),
                ("x86_64-w64-mingw32-ar", "#!/bin/sh\nexit 0\n"),
                ("cargo", "#!/bin/sh\nexit 0\n"),
            ):
                p = mingw_bin / fake_name
                p.write_text(body, encoding="utf-8")
                p.chmod(0o755)
            env_d4 = dict(env_base)
            env_d4["PATH"] = str(mingw_bin)
            env_d4["AWS_LC_SYS_PREBUILT_NASM"] = "true"
            d4 = subprocess.run([str(runner), "--tier", "2", "--structural-only"], env=env_d4, capture_output=True, text=True, check=False)
            self.assertIn("[PASS] ENV-MINGW:", d4.stdout)

            # D6: renamed rustls and renamed workspace ring caught by T2-F7-02, T2-F7-01, T1-F7-04
            repo_d6 = tmp_path / "repo_d6"
            shutil.copytree(repo, repo_d6)
            m_toml = repo_d6 / "crates" / "emumble-mumble" / "Cargo.toml"
            m_toml.write_text(
                m_toml.read_text(encoding="utf-8") + 'my_tls = { package = "rustls", version = "0.23", features = ["ring"] }\n',
                encoding="utf-8",
            )
            ctx_d6 = CheckContext(repo_root=repo_d6, env=env_base)
            self.assertEqual(tier2_structural.check_t2_f7_02(ctx_d6).status, "FAIL")
            self.assertEqual(tier2_structural.check_t2_f7_01(ctx_d6).status, "FAIL")
            self.assertEqual(tier1_structural.check_t1_f7_04(ctx_d6).status, "FAIL")

            repo_d6_ring = tmp_path / "repo_d6_ring"
            shutil.copytree(repo, repo_d6_ring)
            root_ct = repo_d6_ring / "Cargo.toml"
            root_ct.write_text(
                root_ct.read_text(encoding="utf-8") + 'my_crypto = { package = "ring", version = "0.17" }\n',
                encoding="utf-8",
            )
            self.assertEqual(tier2_structural.check_t2_f7_01(CheckContext(repo_root=repo_d6_ring, env=env_base)).status, "FAIL")

            # D1 & D5 on T4-10: SIGABRT/signal kill and invalid UTF-8 tree.json/--help must FAIL without crashing
            repo_t4 = tmp_path / "repo_t4"
            shutil.copytree(repo, repo_t4)
            (repo_t4 / "crates" / "emumble-app" / "src" / "main.rs").write_text(
                COMPLIANT_APP_MAIN_RS
                .replace('process::exit(1);', 'process::abort();')
                .replace(
                    'let _ = fs::write(&path, r#"{"elements":[],"accessibility":[]}"#);',
                    'let _ = fs::write(&path, b"\\xff\\xfe{bad");',
                ),
                encoding="utf-8",
            )
            res_t4 = tier4_structural.check_t4_10(CheckContext(repo_root=repo_t4, env=env_base))
            self.assertEqual(res_t4.status, "FAIL")
            self.assertIn("emumble-tree", res_t4.details)
            self.assertIn("emumble-no-display", res_t4.details)


if __name__ == "__main__":
    unittest.main()
