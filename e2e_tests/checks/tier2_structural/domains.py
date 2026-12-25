"""Tier 2 domain runtime code hygiene and isolation checks (T2-F3-01/02/04)."""

from __future__ import annotations

import re
from pathlib import Path

from checks.common import (
    CheckContext,
    CheckResult,
    DOMAIN_CRATES,
    collect_crate_src_files,
    find_ungated_unsafe_and_extern,
    is_module_gated_by_parent,
    module_prefix_for_file,
    strip_rust_cfg_test_blocks,
    strip_rust_comments_and_strings,
)


def _sort_src_files_topologically(src_dir: Path, rs_files: list[Path]) -> list[Path]:
    return sorted(
        rs_files,
        key=lambda p: (
            len(p.relative_to(src_dir).parts),
            0 if p.name in ("lib.rs", "main.rs", "mod.rs") else 1,
            p.relative_to(src_dir).as_posix(),
        ),
    )


def check_t2_f3_01(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F3-01", 2, "F3"
    findings: list[str] = []
    files_checked = 0

    for crate in DOMAIN_CRATES:
        src_dir = ctx.repo_root / "crates" / crate / "src"
        if not src_dir.is_dir():
            return ctx.make_result(cid, tier, feat, "FAIL", f"Missing domain crate src dir: {src_dir}")
        rs_files = _sort_src_files_topologically(src_dir, collect_crate_src_files(src_dir))
        if not rs_files:
            return ctx.make_result(cid, tier, feat, "FAIL", f"No .rs files found in {src_dir}")

        test_mods: set[str] = set()
        for path in rs_files:
            rel_parts = path.relative_to(src_dir).parts
            if is_module_gated_by_parent(rel_parts, test_mods):
                continue
            prefix = module_prefix_for_file(rel_parts)
            raw = path.read_text(encoding="utf-8")
            cleaned, mods, whole_test = strip_rust_cfg_test_blocks(strip_rust_comments_and_strings(raw))
            if whole_test:
                if prefix:
                    test_mods.add(prefix)
                continue
            for m in mods:
                test_mods.add(f"{prefix}/{m}" if prefix else m)
            files_checked += 1
            for m in re.finditer(r"\b(?:todo|unimplemented)\s*!\s*[\(\[\{]", cleaned):
                line_no = cleaned.count("\n", 0, m.start()) + 1
                findings.append(f"{path.relative_to(ctx.repo_root)}:{line_no}: {m.group(0)}")

    if findings:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"Found {len(findings)} todo!/unimplemented! macro(s) in non-test domain runtime code",
            "\n".join(findings),
        )
    return ctx.make_result(cid, tier, feat, "PASS", f"Zero todo!/unimplemented! macros across {files_checked} domain runtime files")


def check_t2_f3_02(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F3-02", 2, "F3"
    ungated_findings: list[str] = []

    for crate in DOMAIN_CRATES:
        src_dir = ctx.repo_root / "crates" / crate / "src"
        if not src_dir.is_dir():
            return ctx.make_result(cid, tier, feat, "FAIL", f"Missing domain crate src dir: {src_dir}")
        rs_files = _sort_src_files_topologically(src_dir, collect_crate_src_files(src_dir))
        if not rs_files:
            return ctx.make_result(cid, tier, feat, "FAIL", f"No .rs files found in {src_dir}")

        test_mods: set[str] = set()
        target_os_mods: set[str] = set()
        for path in rs_files:
            rel_parts = path.relative_to(src_dir).parts
            if is_module_gated_by_parent(rel_parts, test_mods):
                continue
            prefix = module_prefix_for_file(rel_parts)
            raw = path.read_text(encoding="utf-8")
            cleaned, tmods, whole_test = strip_rust_cfg_test_blocks(strip_rust_comments_and_strings(raw))
            if whole_test:
                if prefix:
                    test_mods.add(prefix)
                continue
            for m in tmods:
                test_mods.add(f"{prefix}/{m}" if prefix else m)
            parent_gated = is_module_gated_by_parent(rel_parts, target_os_mods)
            issues, os_mods = find_ungated_unsafe_and_extern(cleaned, file_already_gated=parent_gated)
            for m in os_mods:
                target_os_mods.add(f"{prefix}/{m}" if prefix else m)
            for line_no, snippet in issues:
                ungated_findings.append(f"{path.relative_to(ctx.repo_root)}:{line_no}: {snippet}")

    if ungated_findings:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"Found {len(ungated_findings)} unsafe/extern item(s) not gated behind #[cfg(target_os = ...)]",
            "\n".join(ungated_findings),
        )

    manifest = ctx.repo_root / "Cargo.toml"
    cmd = ["cargo", "check", "--manifest-path", str(manifest)]
    for crate in DOMAIN_CRATES:
        cmd.extend(["-p", crate])
    res = ctx.run(cmd, timeout=180.0)
    if res.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Domain crates failed Linux cargo check: {res.combined}")
    return ctx.make_result(cid, tier, feat, "PASS", "All unsafe/extern blocks in domain crates are #[cfg(target_os = ...)]-gated and build cleanly on Linux")


def check_t2_f3_04(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F3-04", 2, "F3"
    manifest = ctx.repo_root / "Cargo.toml"
    failures: list[str] = []
    for crate in DOMAIN_CRATES:
        res = ctx.run(["cargo", "check", "--manifest-path", str(manifest), "-p", crate], timeout=180.0)
        if res.returncode != 0:
            failures.append(f"{crate} (rc={res.returncode}): {res.combined}")
    if failures:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Isolated cargo check failed for {len(failures)} domain crate(s)", "\n".join(failures))
    return ctx.make_result(cid, tier, feat, "PASS", "Each of the 4 domain crates passes cargo check independently")
