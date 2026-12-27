"""Tier 1 workspace separation checks (T1-F1-01..T1-F1-05)."""

from __future__ import annotations

import re
from pathlib import Path

from checks.common import (
    CheckContext,
    CheckResult,
    EXPECTED_WORKSPACE_CRATES,
    RUNE_PINNED_REV,
    RUNE_REPO_SUBSTR,
    build_metadata_maps,
    load_toml,
    reachable_pkg_ids,
)


def check_t1_f1_01(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F1-01", 1, "F1"
    root_toml, err = load_toml(ctx.repo_root / "Cargo.toml")
    if err or root_toml is None:
        return ctx.make_result(cid, tier, feat, "FAIL", err or "Cannot load root Cargo.toml")

    if "package" in root_toml:
        return ctx.make_result(cid, tier, feat, "FAIL", "Root Cargo.toml must be a virtual workspace (found [package])")

    ws = root_toml.get("workspace")
    if not isinstance(ws, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", "Root Cargo.toml missing [workspace] table")
    if ws.get("resolver") != "3":
        return ctx.make_result(cid, tier, feat, "FAIL", f"Expected workspace.resolver = '3', got {ws.get('resolver')!r}")
    excludes = ws.get("exclude") or []
    if not isinstance(excludes, list) or "e2e_tests" not in excludes:
        return ctx.make_result(cid, tier, feat, "FAIL", f"workspace.exclude must include 'e2e_tests' (got {excludes!r})")

    meta, meta_err = ctx.get_metadata(no_deps=False)
    if meta_err or meta is None:
        return ctx.make_result(cid, tier, feat, "FAIL", meta_err or "cargo metadata failed")

    _, ws_name_to_pkg, _ = build_metadata_maps(meta)
    actual = set(ws_name_to_pkg.keys())
    expected = set(EXPECTED_WORKSPACE_CRATES)
    if actual != expected or len(meta.get("workspace_members", [])) != len(expected):
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"Workspace member mismatch: expected {sorted(expected)}, got {sorted(actual)}",
        )
    return ctx.make_result(cid, tier, feat, "PASS", "Virtual workspace resolver=3, excludes e2e_tests, exact 6 members")


def check_t1_f1_02(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F1-02", 1, "F1"
    if (ctx.repo_root / "src").exists():
        return ctx.make_result(cid, tier, feat, "FAIL", "Legacy root src/ directory still exists")

    meta, meta_err = ctx.get_metadata(no_deps=False)
    if meta_err or meta is None:
        return ctx.make_result(cid, tier, feat, "FAIL", meta_err or "cargo metadata failed")

    _, ws_name_to_pkg, _ = build_metadata_maps(meta)
    missing = [c for c in EXPECTED_WORKSPACE_CRATES if c not in ws_name_to_pkg]
    if missing:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Missing workspace crates: {missing}")

    bad_edition: list[str] = []
    for name in EXPECTED_WORKSPACE_CRATES:
        ed = ws_name_to_pkg[name].get("edition")
        if ed != "2024":
            bad_edition.append(f"{name}={ed!r}")
    if bad_edition:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Crates not using edition 2024: {bad_edition}")

    app_pkg = ws_name_to_pkg["emumble-app"]
    targets = app_pkg.get("targets", [])
    has_bin = False
    has_lib = False
    missing_paths: list[str] = []
    for tgt in targets:
        kinds = tgt.get("kind", [])
        src_path = Path(tgt.get("src_path", ""))
        if "bin" in kinds and tgt.get("name") == "emumble":
            has_bin = True
            if not src_path.is_file():
                missing_paths.append(str(src_path))
        if "lib" in kinds:
            has_lib = True
            if not src_path.is_file():
                missing_paths.append(str(src_path))

    if not has_bin or not has_lib or missing_paths:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"emumble-app targets invalid (has_bin={has_bin}, has_lib={has_lib}, missing_paths={missing_paths})",
        )
    return ctx.make_result(cid, tier, feat, "PASS", "All 6 crates edition=2024, emumble-app exposes lib+bin, root src/ absent")


def check_t1_f1_03(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F1-03", 1, "F1"
    manifest = ctx.repo_root / "Cargo.toml"
    tree_res = ctx.run(["cargo", "tree", "--manifest-path", str(manifest), "-p", "emumble-core", "--prefix", "none"])
    if tree_res.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"cargo tree -p emumble-core failed: {tree_res.combined}")

    siblings = set(EXPECTED_WORKSPACE_CRATES) - {"emumble-core"}
    forbidden_tree: list[str] = []
    for raw_line in tree_res.stdout.splitlines():
        m = re.match(r"^([A-Za-z0-9_-]+)\s+v\d+", raw_line.strip())
        if not m:
            continue
        pkg_name = m.group(1)
        if pkg_name == "rune" or pkg_name.startswith("rune-") or pkg_name in siblings:
            forbidden_tree.append(pkg_name)

    meta, meta_err = ctx.get_metadata(no_deps=False)
    if meta_err or meta is None:
        return ctx.make_result(cid, tier, feat, "FAIL", meta_err or "cargo metadata failed")

    id_to_pkg, ws_name_to_pkg, id_to_node = build_metadata_maps(meta)
    core_pkg = ws_name_to_pkg.get("emumble-core")
    if core_pkg is None:
        return ctx.make_result(cid, tier, feat, "FAIL", "emumble-core missing from workspace metadata")

    reachable = reachable_pkg_ids(core_pkg["id"], id_to_node, only_normal=False)
    forbidden_meta: list[str] = []
    for pid in reachable:
        name = id_to_pkg.get(pid, {}).get("name", "")
        if name == "rune" or name.startswith("rune-") or name in siblings:
            forbidden_meta.append(name)

    if forbidden_tree or forbidden_meta:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"emumble-core leaks forbidden deps: tree={sorted(set(forbidden_tree))}, meta={sorted(set(forbidden_meta))}",
        )
    return ctx.make_result(cid, tier, feat, "PASS", "emumble-core has zero rune* and zero sibling workspace deps")


def check_t1_f1_04(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F1-04", 1, "F1"
    manifest = ctx.repo_root / "Cargo.toml"
    lock_data, lock_err = load_toml(ctx.repo_root / "Cargo.lock")
    if lock_err or lock_data is None:
        return ctx.make_result(cid, tier, feat, "FAIL", lock_err or "Missing Cargo.lock")

    root_toml, root_err = load_toml(manifest)
    if root_err or root_toml is None:
        return ctx.make_result(cid, tier, feat, "FAIL", root_err or "Missing root Cargo.toml")
    ws_deps = (root_toml.get("workspace") or {}).get("dependencies") or {}
    rune_spec = ws_deps.get("rune") if isinstance(ws_deps, dict) else None
    rune_features = rune_spec.get("features") if isinstance(rune_spec, dict) else None
    if not isinstance(rune_features, list) or "native-file-dialog" not in rune_features:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"[workspace.dependencies].rune must enable the native-file-dialog feature (got {rune_spec!r})",
        )

    packages = lock_data.get("package", [])
    rune_pkgs = [p for p in packages if isinstance(p, dict) and p.get("name") == "rune"]
    if not rune_pkgs:
        return ctx.make_result(cid, tier, feat, "FAIL", "Cargo.lock has no 'rune' package entry")

    for pkg in packages:
        if not isinstance(pkg, dict):
            continue
        src = str(pkg.get("source", ""))
        if RUNE_REPO_SUBSTR in src and RUNE_PINNED_REV not in src:
            return ctx.make_result(
                cid,
                tier,
                feat,
                "FAIL",
                f"Cargo.lock package {pkg.get('name')} has wrong rune rev: {src}",
            )
    if not any(RUNE_REPO_SUBSTR in str(p.get("source", "")) and RUNE_PINNED_REV in str(p.get("source", "")) for p in rune_pkgs):
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"Cargo.lock rune package missing pinned rev {RUNE_PINNED_REV}: {rune_pkgs}",
        )

    chk = ctx.run(["cargo", "check", "--manifest-path", str(manifest), "--workspace"], timeout=240.0)
    if chk.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"cargo check --workspace failed (rc={chk.returncode})", chk.combined)

    bld = ctx.run(["cargo", "build", "--manifest-path", str(manifest), "-p", "emumble-core", "--lib"], timeout=240.0)
    if bld.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"cargo build -p emumble-core --lib failed (rc={bld.returncode})", bld.combined)

    return ctx.make_result(
        cid,
        tier,
        feat,
        "PASS",
        f"Workspace checks, rune native-file-dialog enabled, emumble-core builds, Cargo.lock pins rune@{RUNE_PINNED_REV[:8]}",
    )


def check_t1_f1_05(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F1-05", 1, "F1"
    manifest = ctx.repo_root / "Cargo.toml"
    fmt = ctx.run(["cargo", "fmt", "--manifest-path", str(manifest), "--all", "--check"], timeout=120.0)
    if fmt.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"cargo fmt --all --check failed (rc={fmt.returncode})", fmt.combined)

    clippy = ctx.run(
        ["cargo", "clippy", "--manifest-path", str(manifest), "--workspace", "--all-targets", "--", "-D", "warnings"],
        timeout=240.0,
    )
    if clippy.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"cargo clippy --workspace failed (rc={clippy.returncode})", clippy.combined)

    return ctx.make_result(cid, tier, feat, "PASS", "cargo fmt --all --check and cargo clippy --workspace pass")
