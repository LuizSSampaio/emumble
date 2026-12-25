"""Core constants, result models, and execution context for E2E structural checks."""

from __future__ import annotations

import json
import os
import shutil
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Literal, Mapping

from .process import CmdResult, run_cmd


StatusType = Literal["PASS", "FAIL", "SKIP"]

EXPECTED_WORKSPACE_CRATES: tuple[str, ...] = (
    "emumble-core",
    "emumble-mumble",
    "emumble-audio",
    "emumble-media",
    "emumble-vdo",
    "emumble-app",
)

DOMAIN_CRATES: tuple[str, ...] = (
    "emumble-mumble",
    "emumble-audio",
    "emumble-media",
    "emumble-vdo",
)

RUNE_PINNED_REV = "974a6c17c2a99c0d04e817ebe3fb7d29394bd37b"
RUNE_REPO_SUBSTR = "github.com/anomalyco/rune"


@dataclass(frozen=True)
class CheckResult:
    check_id: str
    tier: int
    feature: str
    status: StatusType
    summary: str
    details: str = ""

    def format_line(self) -> str:
        return f"[{self.status}] {self.check_id} ({self.feature}): {self.summary}"

    def to_dict(self) -> dict[str, Any]:
        return {
            "check_id": self.check_id,
            "tier": self.tier,
            "feature": self.feature,
            "status": self.status,
            "summary": self.summary,
            "details": self.details,
        }


@dataclass
class CheckContext:
    repo_root: Path
    strict_env: bool = False
    structural_only: bool = False
    env: Mapping[str, str] | None = None
    _metadata_cache: dict[str, Any] | None = field(default=None, init=False, repr=False)
    _metadata_err: str | None = field(default=None, init=False, repr=False)
    _metadata_loaded: bool = field(default=False, init=False, repr=False)
    _metadata_no_deps_cache: dict[str, Any] | None = field(default=None, init=False, repr=False)
    _metadata_no_deps_err: str | None = field(default=None, init=False, repr=False)
    _metadata_no_deps_loaded: bool = field(default=False, init=False, repr=False)

    def make_result(
        self,
        check_id: str,
        tier: int,
        feature: str,
        status: StatusType,
        summary: str,
        details: str = "",
    ) -> CheckResult:
        final_status: StatusType = status
        final_summary = summary
        if status == "SKIP" and self.strict_env:
            final_status = "FAIL"
            final_summary = f"[strict-env] {summary}"
        return CheckResult(
            check_id=check_id,
            tier=tier,
            feature=feature,
            status=final_status,
            summary=final_summary,
            details=details,
        )

    def build_env(self, extra: Mapping[str, str] | None = None) -> dict[str, str]:
        base = dict(self.env) if self.env is not None else dict(os.environ)
        if extra:
            base.update(extra)
        return base

    def which(self, tool: str) -> str | None:
        env = self.build_env()
        return shutil.which(tool, path=env.get("PATH"))

    def cargo_home(self) -> Path:
        env = self.build_env()
        val = env.get("CARGO_HOME")
        if val:
            return Path(val)
        home = env.get("HOME") or str(Path.home())
        return Path(home) / ".cargo"

    def run(
        self,
        cmd: list[str],
        cwd: Path | None = None,
        extra_env: Mapping[str, str] | None = None,
        timeout: float = 180.0,
    ) -> CmdResult:
        return run_cmd(
            cmd,
            cwd=cwd or self.repo_root,
            env=self.build_env(extra_env),
            timeout=timeout,
        )

    def get_metadata(self, no_deps: bool = False) -> tuple[dict[str, Any] | None, str | None]:
        if no_deps and self._metadata_no_deps_loaded:
            return self._metadata_no_deps_cache, self._metadata_no_deps_err
        if not no_deps and self._metadata_loaded:
            return self._metadata_cache, self._metadata_err

        manifest = self.repo_root / "Cargo.toml"
        if not manifest.is_file():
            err = f"Missing root Cargo.toml at {manifest}"
            if no_deps:
                self._metadata_no_deps_loaded = True
                self._metadata_no_deps_err = err
            else:
                self._metadata_loaded = True
                self._metadata_err = err
            return None, err

        cmd = ["cargo", "metadata", "--manifest-path", str(manifest), "--format-version", "1"]
        if no_deps:
            cmd.append("--no-deps")

        res = self.run(cmd, timeout=120.0)
        data: dict[str, Any] | None = None
        err: str | None = None
        if res.timed_out:
            err = f"cargo metadata timed out: {res.combined}"
        elif res.returncode != 0:
            err = f"cargo metadata failed (rc={res.returncode}): {res.combined}"
        else:
            try:
                parsed = json.loads(res.stdout)
                if not isinstance(parsed, dict):
                    err = "cargo metadata output was not a JSON object"
                else:
                    data = parsed
            except json.JSONDecodeError as exc:
                err = f"cargo metadata emitted invalid JSON: {exc}"

        if no_deps:
            self._metadata_no_deps_cache = data
            self._metadata_no_deps_err = err
            self._metadata_no_deps_loaded = True
        else:
            self._metadata_cache = data
            self._metadata_err = err
            self._metadata_loaded = True
        return data, err
