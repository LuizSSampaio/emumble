"""Tier 1 domain service crate boundary checks (T1-F3-01..T1-F3-05)."""

from __future__ import annotations

from pathlib import Path

from checks.common import (
    CheckContext,
    CheckResult,
    DOMAIN_CRATES,
    build_metadata_maps,
    reachable_pkg_ids,
)


def check_t1_f3_01(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F3-01", 1, "F3"
    meta, meta_err = ctx.get_metadata(no_deps=False)
    if meta_err or meta is None:
        return ctx.make_result(cid, tier, feat, "FAIL", meta_err or "cargo metadata failed")

    id_to_pkg, ws_name_to_pkg, id_to_node = build_metadata_maps(meta)
    ws_names = set(ws_name_to_pkg.keys())
    missing = [c for c in DOMAIN_CRATES if c not in ws_name_to_pkg]
    if missing:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Missing domain crates: {missing}")

    violations: list[str] = []
    for crate in DOMAIN_CRATES:
        pkg = ws_name_to_pkg[crate]
        for dep in pkg.get("dependencies", []):
            dname = dep.get("name", "")
            if (dname in ws_names and dname != "emumble-core") or dname == "rune" or dname.startswith("rune-"):
                violations.append(f"{crate} direct dep {dname}")

        reach = reachable_pkg_ids(pkg["id"], id_to_node, only_normal=False)
        for pid in reach:
            pname = id_to_pkg.get(pid, {}).get("name", "")
            if (pname in ws_names and pname != "emumble-core") or pname == "rune" or pname.startswith("rune-"):
                violations.append(f"{crate} transitive dep {pname}")

    if violations:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Domain crate boundary violations: {sorted(set(violations))}")
    return ctx.make_result(cid, tier, feat, "PASS", "All 4 domain crates depend strictly on emumble-core only")


def check_t1_f3_02(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F3-02", 1, "F3"
    manifest = ctx.repo_root / "Cargo.toml"
    failures: list[str] = []
    for crate in DOMAIN_CRATES:
        res = ctx.run(["cargo", "test", "--manifest-path", str(manifest), "-p", crate], timeout=180.0)
        if res.returncode != 0:
            failures.append(f"{crate} (rc={res.returncode}): {res.combined}")
    if failures:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Domain crate tests failed for {len(failures)} crate(s)", "\n".join(failures))
    return ctx.make_result(cid, tier, feat, "PASS", "All 4 domain crates pass cargo test independently")


def check_t1_f3_03(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F3-03", 1, "F3"
    manifest = ctx.repo_root / "Cargo.toml"
    res = ctx.run(["cargo", "doc", "--manifest-path", str(manifest), "--workspace", "--no-deps"], timeout=240.0)
    if res.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"cargo doc --workspace --no-deps failed (rc={res.returncode})", res.combined)

    meta, _ = ctx.get_metadata(no_deps=True)
    target_dir = Path(meta["target_directory"]) if (meta and "target_directory" in meta) else (ctx.repo_root / "target")
    missing_docs: list[str] = []
    for crate in DOMAIN_CRATES:
        doc_html = target_dir / "doc" / crate.replace("-", "_") / "index.html"
        if not doc_html.is_file():
            missing_docs.append(str(doc_html))
    if missing_docs:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Generated doc HTML missing: {missing_docs}")
    return ctx.make_result(cid, tier, feat, "PASS", "cargo doc --workspace --no-deps succeeds with all domain docs generated")


def check_t1_f3_05(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F3-05", 1, "F3"
    manifest = ctx.repo_root / "Cargo.toml"
    cmd = ["cargo", "clippy", "--manifest-path", str(manifest)]
    for crate in DOMAIN_CRATES:
        cmd.extend(["-p", crate])
    cmd.extend(["--all-targets", "--", "-D", "warnings"])
    res = ctx.run(cmd, timeout=240.0)
    if res.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Domain crate clippy failed (rc={res.returncode})", res.combined)
    return ctx.make_result(cid, tier, feat, "PASS", "All 4 domain crates pass clippy --all-targets -D warnings")
