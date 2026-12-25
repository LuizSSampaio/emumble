"""Subprocess execution and isolated headless environment helpers."""

from __future__ import annotations

import os
import subprocess
from dataclasses import dataclass
from pathlib import Path
from typing import Mapping


@dataclass(frozen=True)
class CmdResult:
    returncode: int
    stdout: str
    stderr: str
    timed_out: bool = False

    @property
    def combined(self) -> str:
        parts = [p for p in (self.stdout.strip(), self.stderr.strip()) if p]
        return "\n".join(parts)


def run_cmd(
    cmd: list[str],
    cwd: Path,
    env: Mapping[str, str] | None = None,
    timeout: float = 180.0,
) -> CmdResult:
    try:
        proc = subprocess.run(
            cmd,
            cwd=str(cwd),
            env=dict(env) if env is not None else None,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            check=False,
            timeout=timeout,
        )
        return CmdResult(
            returncode=proc.returncode,
            stdout=proc.stdout or "",
            stderr=proc.stderr or "",
            timed_out=False,
        )
    except subprocess.TimeoutExpired as exc:
        out = exc.stdout.decode("utf-8", errors="replace") if isinstance(exc.stdout, bytes) else (exc.stdout or "")
        err = exc.stderr.decode("utf-8", errors="replace") if isinstance(exc.stderr, bytes) else (exc.stderr or "")
        return CmdResult(
            returncode=124,
            stdout=out,
            stderr=f"{err}\nTimed out after {timeout}s".strip(),
            timed_out=True,
        )
    except OSError as exc:
        return CmdResult(
            returncode=127,
            stdout="",
            stderr=f"Failed to execute {cmd[0]}: {exc}",
            timed_out=False,
        )


def make_headless_env(tmp_dir: Path, base_env: Mapping[str, str] | None = None) -> dict[str, str]:
    """Create an isolated XDG/HOME environment with no X11/Wayland display."""
    env = dict(base_env) if base_env is not None else dict(os.environ)
    for sub in ("home", "xdg_config", "xdg_data", "xdg_state", "xdg_cache"):
        p = tmp_dir / sub
        p.mkdir(parents=True, exist_ok=True)
        os.chmod(p, 0o700)
    env["HOME"] = str(tmp_dir / "home")
    env["XDG_CONFIG_HOME"] = str(tmp_dir / "xdg_config")
    env["XDG_DATA_HOME"] = str(tmp_dir / "xdg_data")
    env["XDG_STATE_HOME"] = str(tmp_dir / "xdg_state")
    env["XDG_CACHE_HOME"] = str(tmp_dir / "xdg_cache")
    env["DISPLAY"] = ""
    env["WAYLAND_DISPLAY"] = ""
    env["RUST_LOG"] = env.get("RUST_LOG") or "info"
    for key in (
        "WAYLAND_SOCKET",
        "XDG_RUNTIME_DIR",
        "RUNE_UNIX_BACKEND",
        "WINIT_UNIX_BACKEND",
        "RUNE_DIRS_ROOT",
        "RUNE_PREFS_DIR",
    ):
        env.pop(key, None)
    return env
