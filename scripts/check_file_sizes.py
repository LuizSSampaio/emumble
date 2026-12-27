#!/usr/bin/env python3
"""Enforce the repository's mandatory <= 300-line limit on tracked files."""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

DEFAULT_MAX_LINES = 300
CHECKED_EXTENSIONS = frozenset({".rs", ".py", ".sh", ".nix", ".toml", ".yml", ".yaml", ".md"})
EXEMPT_FILENAMES = frozenset({"Cargo.lock", "devenv.lock", "README.md", "AGENTS.md"})
EXEMPT_DIRS = frozenset({"target", ".git", ".agents", "__pycache__"})


def list_candidate_files(repo_root: Path) -> list[Path]:
    """Return tracked and non-ignored untracked candidate files under repo_root."""
    res = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=repo_root,
        capture_output=True,
        check=True,
    )
    paths: list[Path] = []
    for raw in res.stdout.decode("utf-8", errors="surrogateescape").split("\0"):
        if not raw:
            continue
        rel = Path(raw)
        if any(part in EXEMPT_DIRS for part in rel.parts):
            continue
        if rel.name in EXEMPT_FILENAMES:
            continue
        if rel.suffix not in CHECKED_EXTENSIONS:
            continue
        full = repo_root / rel
        if full.is_file():
            paths.append(rel)
    return sorted(set(paths))


def count_lines(path: Path) -> int:
    """Count lines matching `wc -l` / logical lines (handles missing trailing newline)."""
    data = path.read_bytes()
    if not data:
        return 0
    return data.count(b"\n") + (0 if data.endswith(b"\n") else 1)


def find_violations(repo_root: Path, max_lines: int) -> list[tuple[int, Path]]:
    violations: list[tuple[int, Path]] = []
    for rel in list_candidate_files(repo_root):
        lines = count_lines(repo_root / rel)
        if lines > max_lines:
            violations.append((lines, rel))
    violations.sort(key=lambda item: (-item[0], str(item[1])))
    return violations


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Enforce max line count per file.")
    parser.add_argument(
        "--max-lines",
        type=int,
        default=DEFAULT_MAX_LINES,
        help=f"Maximum allowed lines per file (default: {DEFAULT_MAX_LINES}).",
    )
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=Path(__file__).resolve().parent.parent,
        help="Repository root directory.",
    )
    args = parser.parse_args(argv)
    if args.max_lines < 1:
        print("Error: --max-lines must be >= 1", file=sys.stderr)
        return 2

    repo_root = args.repo_root.resolve()
    violations = find_violations(repo_root, args.max_lines)
    if violations:
        print(
            f"File-size policy violation: {len(violations)} file(s) exceed {args.max_lines} lines:",
            file=sys.stderr,
        )
        for lines, rel in violations:
            print(f"  {lines:5d}  {rel}", file=sys.stderr)
        print("See AGENTS.md for splitting guidelines.", file=sys.stderr)
        return 1

    checked = len(list_candidate_files(repo_root))
    print(f"OK: {checked} file(s) checked, all <= {args.max_lines} lines.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
