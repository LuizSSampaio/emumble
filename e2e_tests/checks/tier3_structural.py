"""Tier 3 pairwise structural, toolchain, and CI alignment checks (3 checks)."""

from __future__ import annotations

import re
from typing import Callable

from .common import (
    CheckContext,
    CheckResult,
    DOMAIN_CRATES,
    NixSyntaxError,
    extract_nix_string_text,
    parse_nix_file,
)
from . import tier1_structural, tier2_structural


def check_t3_01(ctx: CheckContext) -> CheckResult:
    """F1 x F3: Virtual workspace layout + zero cycles + strict domain crate isolation + build/test."""
    cid, tier, feat = "T3-01", 3, "F1xF3"
    sub_checks = [
        tier1_structural.check_t1_f1_01,
        tier1_structural.check_t1_f1_02,
        tier2_structural.check_t2_f1_01,
        tier1_structural.check_t1_f3_01,
    ]
    failures: list[str] = []
    for fn in sub_checks:
        res = fn(ctx)
        if res.status != "PASS":
            failures.append(res.format_line())

    manifest = ctx.repo_root / "Cargo.toml"
    chk = ctx.run(["cargo", "check", "--manifest-path", str(manifest), "--workspace"], timeout=240.0)
    if chk.returncode != 0:
        failures.append(f"[FAIL] cargo check --workspace (rc={chk.returncode}): {chk.combined}")

    test_cmd = ["cargo", "test", "--manifest-path", str(manifest)]
    for crate in DOMAIN_CRATES:
        test_cmd.extend(["-p", crate])
    tst = ctx.run(test_cmd, timeout=240.0)
    if tst.returncode != 0:
        failures.append(f"[FAIL] cargo test domain crates (rc={tst.returncode}): {tst.combined}")

    if failures:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"Workspace x Domain pair check failed ({len(failures)} issue(s))",
            "\n".join(failures),
        )
    return ctx.make_result(cid, tier, feat, "PASS", "Workspace DAG, domain crate boundaries, check, and domain tests all pass")


def check_t3_08(ctx: CheckContext) -> CheckResult:
    """F6 x F7: Consistent devenv.nix integrating Linux native deps + MinGW cross setup without duplicate keys."""
    cid, tier, feat = "T3-08", 3, "F6xF7"
    sub_checks = [
        tier2_structural.check_t2_f6_01,
        tier1_structural.check_t1_f6_01,
        tier1_structural.check_t1_f6_02,
        tier1_structural.check_t1_f6_03,
        tier1_structural.check_t1_f6_04,
        tier2_structural.check_t2_f6_02,
        tier2_structural.check_t2_f6_03,
        tier1_structural.check_t1_f7_02,
        tier2_structural.check_t2_f7_05,
    ]
    failures: list[str] = []
    for fn in sub_checks:
        res = fn(ctx)
        if res.status != "PASS":
            failures.append(res.format_line())

    nix_path = ctx.repo_root / "devenv.nix"
    if nix_path.is_file():
        try:
            summary = parse_nix_file(nix_path.read_text(encoding="utf-8"))
            if summary.duplicate_keys:
                failures.append(f"[FAIL] Duplicate Nix attribute key(s) in devenv.nix: {sorted(set(summary.duplicate_keys))}")

            nix_texts: list[str] = []
            for kpath, toks in summary.top_attrs.items():
                if kpath and kpath[0] in ("env", "scripts", "enterShell"):
                    nix_texts.append(".".join(kpath) + " " + extract_nix_string_text(toks, summary.let_bindings, strip_comments=True))
            joined = "\n".join(nix_texts)
            if not re.search(r"\bFFMPEG_DIR(?:_x86_64_pc_windows_gnu)?\b", joined):
                failures.append("[FAIL] devenv.nix missing FFMPEG_DIR cross-FFmpeg declaration")
            if not re.search(r"\bPKG_CONFIG_ALLOW_CROSS(?:_x86_64_pc_windows_gnu)?\b", joined):
                failures.append("[FAIL] devenv.nix missing PKG_CONFIG_ALLOW_CROSS cross-FFmpeg declaration")
        except (OSError, NixSyntaxError) as exc:
            failures.append(f"[FAIL] devenv.nix parse error: {exc}")
    else:
        failures.append(f"[FAIL] Missing {nix_path}")

    if failures:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"devenv.nix F6xF7 consistency check failed ({len(failures)} issue(s))",
            "\n".join(failures),
        )
    return ctx.make_result(cid, tier, feat, "PASS", "devenv.nix consistently integrates Linux deps, MinGW cross vars, FFmpeg strategy, and zero duplicate keys")


def check_t3_09(ctx: CheckContext) -> CheckResult:
    """F7 x F8: Cross-toolchain alignment across .cargo/config.toml, Cargo.toml/lock, and ci.yml."""
    cid, tier, feat = "T3-09", 3, "F7xF8"
    sub_checks = [
        tier1_structural.check_t1_f7_01,
        tier2_structural.check_t2_f7_04,
        tier1_structural.check_t1_f7_04,
        tier2_structural.check_t2_f7_01,
        tier2_structural.check_t2_f7_02,
        tier2_structural.check_t2_f8_03,
        tier1_structural.check_t1_f8_04,
    ]
    failures: list[str] = []
    for fn in sub_checks:
        res = fn(ctx)
        if res.status != "PASS":
            failures.append(res.format_line())

    if failures:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"Cross-toolchain x CI alignment check failed ({len(failures)} issue(s))",
            "\n".join(failures),
        )
    return ctx.make_result(cid, tier, feat, "PASS", ".cargo/config.toml, aws-lc-rs/zero-ring, and ci.yml MinGW/NASM jobs are aligned")


CHECKS: list[tuple[str, Callable[[CheckContext], CheckResult]]] = [
    ("T3-01", check_t3_01),
    ("T3-08", check_t3_08),
    ("T3-09", check_t3_09),
]


def run_all(ctx: CheckContext) -> list[CheckResult]:
    return [fn(ctx) for _, fn in CHECKS]
