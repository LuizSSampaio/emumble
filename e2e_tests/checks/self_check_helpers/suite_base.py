"""Shared unittest base classes for isolated self-check suites."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from checks import get_check_map
from checks.common import CheckContext

from .compliant_repo import _write_compliant_repo
from .vendor import _build_vendor_and_cargo_home, _generate_lockfile_with_pinned_rune

CHECKS_DIR = Path(__file__).resolve().parent.parent
E2E_DIR = CHECKS_DIR.parent


class FixtureTestCase(unittest.TestCase):
    _tmpdir: tempfile.TemporaryDirectory[str]
    _cargo_home: Path
    _compliant_repo: Path
    _base_env: dict[str, str]

    @classmethod
    def setUpClass(cls) -> None:
        cls._tmpdir = tempfile.TemporaryDirectory()
        root = Path(cls._tmpdir.name)
        cls._cargo_home = _build_vendor_and_cargo_home(root)
        cls._compliant_repo = root / "compliant_repo"
        _write_compliant_repo(cls._compliant_repo)

        cls._base_env = dict(os.environ)
        cls._base_env["CARGO_HOME"] = str(cls._cargo_home)
        cls._base_env.pop("CARGO_TARGET_DIR", None)

        _generate_lockfile_with_pinned_rune(cls._compliant_repo, cls._base_env)
        # Format fixture cleanly so cargo fmt --all --check passes
        subprocess.run(
            ["cargo", "fmt", "--manifest-path", str(cls._compliant_repo / "Cargo.toml"), "--all"],
            cwd=str(cls._compliant_repo),
            env=cls._base_env,
            check=True,
            capture_output=True,
            text=True,
        )

    @classmethod
    def tearDownClass(cls) -> None:
        cls._tmpdir.cleanup()

    def _ctx(
        self,
        repo: Path | None = None,
        strict_env: bool = False,
        structural_only: bool = False,
        extra_env: dict[str, str] | None = None,
    ) -> CheckContext:
        env = dict(self._base_env)
        if extra_env:
            env.update(extra_env)
        return CheckContext(
            repo_root=repo or self._compliant_repo,
            strict_env=strict_env,
            structural_only=structural_only,
            env=env,
        )

    def _copy_repo_without_target(self, dest: Path) -> Path:
        shutil.copytree(
            self._compliant_repo,
            dest,
            ignore=shutil.ignore_patterns("target"),
        )
        return dest

    def _assert_check_fails(self, repo: Path, check_id: str, **ctx_kwargs) -> None:
        check_map = get_check_map()
        _, fn = check_map[check_id]
        res = fn(self._ctx(repo, **ctx_kwargs))
        self.assertEqual(res.status, "FAIL", f"{check_id} unexpectedly returned {res.status}: {res.summary}")


class RegressionTestCase(unittest.TestCase):
    """Base class for static parser, CI, and harness regression suites."""

    def _no_ruby_path(self, tmp: Path) -> str:
        bin_dir = tmp / "no_ruby_bin"
        bin_dir.mkdir(exist_ok=True)
        for tool in ("bash", "cat", "dirname", "grep", "mktemp", "pwd", "python3", "rm", "uname"):
            found = shutil.which(tool)
            if found:
                dst = bin_dir / tool
                if not dst.exists():
                    dst.symlink_to(found)
        return str(bin_dir)

    def _write_minimal_static_repo(self, repo: Path) -> None:
        _write_compliant_repo(repo)
