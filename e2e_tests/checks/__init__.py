"""Registry and CLI runner for all 49 E2E structural, toolchain, CI, and smoke checks."""

from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path
from typing import Callable

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from checks import tier1_structural, tier2_structural, tier3_structural, tier4_structural
    from checks.common import CheckContext, CheckResult
else:
    from . import tier1_structural, tier2_structural, tier3_structural, tier4_structural
    from .common import CheckContext, CheckResult


ALL_TIERS = {
    1: tier1_structural,
    2: tier2_structural,
    3: tier3_structural,
    4: tier4_structural,
}


def get_registered_ids(tiers: list[int] | None = None) -> list[str]:
    selected = tiers if tiers else sorted(ALL_TIERS.keys())
    ids: list[str] = []
    for t in selected:
        mod = ALL_TIERS[t]
        ids.extend(cid for cid, _ in mod.CHECKS)
    return ids


def get_check_map() -> dict[str, tuple[int, Callable[[CheckContext], CheckResult]]]:
    mapping: dict[str, tuple[int, Callable[[CheckContext], CheckResult]]] = {}
    for tier_num, mod in ALL_TIERS.items():
        for cid, fn in mod.CHECKS:
            mapping[cid] = (tier_num, fn)
    return mapping


def run_tiers(
    ctx: CheckContext,
    tiers: list[int] | None = None,
) -> list[CheckResult]:
    selected = tiers if tiers else sorted(ALL_TIERS.keys())
    results: list[CheckResult] = []
    for t in selected:
        results.extend(ALL_TIERS[t].run_all(ctx))
    return results


def _parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="checks",
        description="Run E2E structural checks (Python 3.12 stdlib only).",
    )
    parser.add_argument(
        "--tier",
        type=int,
        action="append",
        choices=[1, 2, 3, 4],
        help="Tier to execute (repeatable). Defaults to all tiers if --all is passed or no tier specified.",
    )
    parser.add_argument(
        "--all",
        action="store_true",
        help="Run all tiers (1..4).",
    )
    parser.add_argument(
        "--structural-only",
        action="store_true",
        help="Indicate structural-only mode (E2E-M1 progressive mode).",
    )
    parser.add_argument(
        "--strict-env",
        action="store_true",
        help="Promote [SKIP] checks to [FAIL].",
    )
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=None,
        help="Path to emumble repository root.",
    )
    parser.add_argument(
        "--list",
        action="store_true",
        help="List registered structural check IDs and exit 0.",
    )
    parser.add_argument(
        "--json-out",
        type=Path,
        default=None,
        help="Optional path to write JSON summary report.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = _parse_args(sys.argv[1:] if argv is None else argv)
    tiers = [1, 2, 3, 4] if args.all or not args.tier else list(dict.fromkeys(args.tier))

    if args.list:
        for t in tiers:
            for cid, _ in ALL_TIERS[t].CHECKS:
                print(f"T{t}: {cid}")
        return 0

    default_root = Path(__file__).resolve().parent.parent.parent
    repo_root = (args.repo_root or Path(os.environ.get("EMUMBLE_REPO_ROOT") or default_root)).resolve()
    strict_env = args.strict_env or os.environ.get("E2E_STRICT_ENV") == "1"
    ctx = CheckContext(
        repo_root=repo_root,
        strict_env=strict_env,
        structural_only=args.structural_only,
    )

    results = run_tiers(ctx, tiers=tiers)
    pass_count = sum(1 for r in results if r.status == "PASS")
    fail_count = sum(1 for r in results if r.status == "FAIL")
    skip_count = sum(1 for r in results if r.status == "SKIP")

    for r in results:
        print(r.format_line())
        if r.status == "FAIL" and r.details:
            for line in r.details.splitlines():
                print(f"    {line}")

    if args.json_out is not None:
        payload = {
            "pass": pass_count,
            "fail": fail_count,
            "skip": skip_count,
            "results": [r.to_dict() for r in results],
        }
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(json.dumps(payload, indent=2), encoding="utf-8")

    return 0 if (fail_count == 0 and pass_count > 0) else 1


if __name__ == "__main__":
    raise SystemExit(main())
