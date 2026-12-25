"""Tier 2 workspace DAG, isolation, and headless emumble-core checks (T2-F1-01/02/04/05)."""

from __future__ import annotations

import json
import tempfile
from pathlib import Path

from checks.common import (
    CheckContext,
    CheckResult,
    DOMAIN_CRATES,
    build_metadata_maps,
    find_resolve_cycles,
    load_toml,
    make_headless_env,
    reachable_pkg_ids,
)


def check_t2_f1_01(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F1-01", 2, "F1"
    meta, meta_err = ctx.get_metadata(no_deps=False)
    if meta_err or meta is None:
        return ctx.make_result(cid, tier, feat, "FAIL", meta_err or "cargo metadata failed")

    cycles = find_resolve_cycles(meta)
    if cycles:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Dependency cycle detected in cargo resolve graph: {cycles[0]}", "\n".join(" -> ".join(c) for c in cycles))
    return ctx.make_result(cid, tier, feat, "PASS", "Zero cycles across all normal, dev, and build dependency edges")


def check_t2_f1_02(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F1-02", 2, "F1"
    meta, meta_err = ctx.get_metadata(no_deps=False)
    if meta_err or meta is None:
        return ctx.make_result(cid, tier, feat, "FAIL", meta_err or "cargo metadata failed")

    id_to_pkg, ws_name_to_pkg, id_to_node = build_metadata_maps(meta)
    missing = [c for c in DOMAIN_CRATES if c not in ws_name_to_pkg]
    if missing:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Missing domain crates: {missing}")

    leaks: list[str] = []
    for crate in DOMAIN_CRATES:
        reach = reachable_pkg_ids(ws_name_to_pkg[crate]["id"], id_to_node, only_normal=False)
        for pid in reach:
            pname = id_to_pkg.get(pid, {}).get("name", "")
            if pname == "rune" or pname.startswith("rune-"):
                leaks.append(f"{crate} -> {pname}")
    if leaks:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Domain crate(s) transitively depend on rune*: {sorted(set(leaks))}")
    return ctx.make_result(cid, tier, feat, "PASS", "None of the 4 domain crates depend directly or transitively on rune*")


def check_t2_f1_04(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F1-04", 2, "F1"
    root_toml, root_err = load_toml(ctx.repo_root / "Cargo.toml")
    if root_err or root_toml is None:
        return ctx.make_result(cid, tier, feat, "FAIL", root_err or "Missing root Cargo.toml")

    excludes = (root_toml.get("workspace") or {}).get("exclude") or []
    if not isinstance(excludes, list) or "e2e_tests" not in excludes:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Root Cargo.toml workspace.exclude must contain 'e2e_tests' (got {excludes!r})")

    root_meta, root_meta_err = ctx.get_metadata(no_deps=True)
    if root_meta_err or root_meta is None:
        return ctx.make_result(cid, tier, feat, "FAIL", root_meta_err or "Root cargo metadata --no-deps failed")

    e2e_dir = (ctx.repo_root / "e2e_tests").resolve()
    for pkg in root_meta.get("packages", []):
        mpath = Path(pkg.get("manifest_path", "")).resolve()
        if pkg.get("name") == "e2e_tests" or e2e_dir in mpath.parents:
            return ctx.make_result(cid, tier, feat, "FAIL", f"Root workspace contaminated by e2e_tests package: {mpath}")

    e2e_manifest = ctx.repo_root / "e2e_tests" / "Cargo.toml"
    if not e2e_manifest.is_file():
        if ctx.structural_only:
            return ctx.make_result(
                cid,
                tier,
                feat,
                "SKIP",
                "e2e_tests/Cargo.toml not yet created (expected in E2E-M4); root exclude verified",
            )
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"Missing {e2e_manifest}; cannot verify standalone e2e_tests workspace isolation",
        )

    e2e_toml, e2e_err = load_toml(e2e_manifest)
    if e2e_err or e2e_toml is None:
        return ctx.make_result(cid, tier, feat, "FAIL", e2e_err or "Invalid e2e_tests/Cargo.toml")
    if "workspace" not in e2e_toml or not isinstance(e2e_toml["workspace"], dict):
        return ctx.make_result(cid, tier, feat, "FAIL", "e2e_tests/Cargo.toml missing standalone [workspace] table")

    e2e_meta_res = ctx.run(
        ["cargo", "metadata", "--manifest-path", str(e2e_manifest), "--no-deps", "--format-version", "1"],
        cwd=e2e_dir,
        timeout=120.0,
    )
    if e2e_meta_res.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"e2e_tests cargo metadata failed: {e2e_meta_res.combined}")

    try:
        e2e_meta = json.loads(e2e_meta_res.stdout)
    except json.JSONDecodeError as exc:
        return ctx.make_result(cid, tier, feat, "FAIL", f"e2e_tests cargo metadata invalid JSON: {exc}")

    ws_members = e2e_meta.get("workspace_members", [])
    ws_root = Path(e2e_meta.get("workspace_root", "")).resolve()
    if len(ws_members) != 1 or ws_root != e2e_dir:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"e2e_tests workspace not isolated (members={len(ws_members)}, ws_root={ws_root})",
        )
    return ctx.make_result(cid, tier, feat, "PASS", "e2e_tests/Cargo.toml forms an isolated 1-member workspace excluded from root")


def check_t2_f1_05(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F1-05", 2, "F1"
    meta, meta_err = ctx.get_metadata(no_deps=False)
    if meta_err or meta is None:
        return ctx.make_result(cid, tier, feat, "FAIL", meta_err or "cargo metadata failed")

    id_to_pkg, ws_name_to_pkg, id_to_node = build_metadata_maps(meta)
    core_pkg = ws_name_to_pkg.get("emumble-core")
    if core_pkg is None:
        return ctx.make_result(cid, tier, feat, "FAIL", "emumble-core missing from workspace")

    forbidden = {"rustls", "tokio-rustls", "aws-lc-rs", "aws-lc-sys", "ring"}
    reach = reachable_pkg_ids(core_pkg["id"], id_to_node, only_normal=False)
    leaks = sorted({id_to_pkg[pid]["name"] for pid in reach if pid in id_to_pkg and id_to_pkg[pid]["name"] in forbidden})
    if leaks:
        return ctx.make_result(cid, tier, feat, "FAIL", f"emumble-core depends on forbidden TLS/crypto crates: {leaks}")

    manifest = ctx.repo_root / "Cargo.toml"
    with tempfile.TemporaryDirectory() as tmp:
        headless_env = make_headless_env(Path(tmp), ctx.build_env())
        res = ctx.run(
            ["cargo", "test", "--manifest-path", str(manifest), "-p", "emumble-core", "--lib"],
            extra_env=headless_env,
            timeout=180.0,
        )
    if res.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"emumble-core --lib tests failed in headless env (rc={res.returncode})", res.combined)
    return ctx.make_result(cid, tier, feat, "PASS", "emumble-core is free of rustls/crypto deps and passes --lib tests headlessly")
