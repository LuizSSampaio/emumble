"""Tier 2 Windows cross-toolchain, zero-ring, and portability checks (T2-F7-01/02/04/05)."""

from __future__ import annotations

import re
from typing import Any

from checks.common import (
    CheckContext,
    CheckResult,
    NixSyntaxError,
    build_metadata_maps,
    extract_nix_string_text,
    iter_dep_specs,
    load_toml,
    parse_nix_file,
)


def check_t2_f7_01(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F7-01", 2, "F7"
    manifest = ctx.repo_root / "Cargo.toml"
    tree = ctx.run(["cargo", "tree", "--manifest-path", str(manifest), "--workspace", "--target", "all", "--prefix", "none"])
    if tree.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"cargo tree --target all failed: {tree.combined}")

    for raw_line in tree.stdout.splitlines():
        line = raw_line.strip()
        if re.match(r"^ring\s+v\d+", line):
            return ctx.make_result(cid, tier, feat, "FAIL", f"Active 'ring' dependency resolved in cargo tree: {line}")

    meta, meta_err = ctx.get_metadata(no_deps=False)
    if meta_err or meta is None:
        return ctx.make_result(cid, tier, feat, "FAIL", meta_err or "cargo metadata failed")

    id_to_pkg, ws_name_to_pkg, id_to_node = build_metadata_maps(meta)
    for nid, node in id_to_node.items():
        pname = id_to_pkg.get(nid, {}).get("name", "")
        if pname in ("rustls", "rustls-webpki") and "ring" in (node.get("features") or []):
            return ctx.make_result(cid, tier, feat, "FAIL", f"{pname} enables 'ring' feature in cargo metadata resolve")

    for wname, wpkg in ws_name_to_pkg.items():
        wnode = id_to_node.get(wpkg["id"], {})
        for dep in wnode.get("deps", []):
            if id_to_pkg.get(dep.get("pkg", ""), {}).get("name") == "ring":
                return ctx.make_result(cid, tier, feat, "FAIL", f"Workspace crate {wname} resolves edge to 'ring'")

    toml_paths = [ctx.repo_root / "Cargo.toml"] + sorted((ctx.repo_root / "crates").glob("*/Cargo.toml"))
    for path in toml_paths:
        data, err = load_toml(path)
        if err or data is None:
            return ctx.make_result(cid, tier, feat, "FAIL", err or f"Invalid TOML in {path}")
        if path == ctx.repo_root / "Cargo.toml":
            ws_deps = (data.get("workspace") or {}).get("dependencies") or {}
            if isinstance(ws_deps, dict):
                for wkey, wspec in ws_deps.items():
                    if wkey == "ring" or (isinstance(wspec, dict) and wspec.get("package") == "ring"):
                        return ctx.make_result(cid, tier, feat, "FAIL", f"Root [workspace.dependencies].{wkey} declares 'ring'")
                    if (
                        wkey == "rustls" or (isinstance(wspec, dict) and wspec.get("package") == "rustls")
                    ) and isinstance(wspec, dict) and "ring" in (wspec.get("features") or []):
                        return ctx.make_result(cid, tier, feat, "FAIL", f"Root [workspace.dependencies].{wkey} enables 'ring'")
        for sec, dep_name, spec in iter_dep_specs(data):
            if dep_name == "ring" or (isinstance(spec, dict) and spec.get("package") == "ring"):
                return ctx.make_result(cid, tier, feat, "FAIL", f"{path} [{sec}] declares direct 'ring' dependency")
            is_rustls = dep_name == "rustls" or (isinstance(spec, dict) and spec.get("package") == "rustls")
            if is_rustls and isinstance(spec, dict) and "ring" in (spec.get("features") or []):
                return ctx.make_result(cid, tier, feat, "FAIL", f"{path} [{sec}].{dep_name} rustls enables 'ring'")

    return ctx.make_result(cid, tier, feat, "PASS", "Zero active or direct 'ring' dependencies across all targets and manifests")


def check_t2_f7_02(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F7-02", 2, "F7"
    root_toml, root_err = load_toml(ctx.repo_root / "Cargo.toml")
    if root_err or root_toml is None:
        return ctx.make_result(cid, tier, feat, "FAIL", root_err or "Missing root Cargo.toml")

    ws_deps = (root_toml.get("workspace") or {}).get("dependencies") or {}
    ws_rustls_map: dict[str, Any] = {}
    found_any = False

    if isinstance(ws_deps, dict):
        for wkey, wspec in ws_deps.items():
            if wkey == "rustls" or (isinstance(wspec, dict) and wspec.get("package") == "rustls"):
                found_any = True
                ws_rustls_map[str(wkey)] = wspec
                if not isinstance(wspec, dict) or wspec.get("default-features") is not False:
                    return ctx.make_result(cid, tier, feat, "FAIL", f"[workspace.dependencies].{wkey} must set default-features = false (got {wspec!r})")
                if "ring" in (wspec.get("features") or []):
                    return ctx.make_result(cid, tier, feat, "FAIL", f"[workspace.dependencies].{wkey} enables 'ring'")

    for member_toml in sorted((ctx.repo_root / "crates").glob("*/Cargo.toml")):
        mdata, merr = load_toml(member_toml)
        if merr or mdata is None:
            return ctx.make_result(cid, tier, feat, "FAIL", merr or f"Invalid TOML in {member_toml}")
        for sec, dep_name, spec in iter_dep_specs(mdata):
            is_renamed_rustls = isinstance(spec, dict) and spec.get("package") == "rustls"
            is_ws_rustls_ref = isinstance(spec, dict) and spec.get("workspace") is True and dep_name in ws_rustls_map
            if dep_name != "rustls" and not is_renamed_rustls and not is_ws_rustls_ref:
                continue
            found_any = True
            if not isinstance(spec, dict):
                return ctx.make_result(cid, tier, feat, "FAIL", f"{member_toml.parent.name} [{sec}].{dep_name} rustls must set default-features = false")
            if spec.get("workspace") is True:
                ws_entry = ws_rustls_map.get(dep_name)
                if not isinstance(ws_entry, dict) or ws_entry.get("default-features") is not False:
                    return ctx.make_result(cid, tier, feat, "FAIL", f"{member_toml.parent.name} inherits {dep_name} without default-features = false")
                if spec.get("default-features") is True or "ring" in (spec.get("features") or []):
                    return ctx.make_result(cid, tier, feat, "FAIL", f"{member_toml.parent.name} [{sec}].{dep_name} overrides rustls unsafely: {spec!r}")
            else:
                if spec.get("default-features") is not False or "ring" in (spec.get("features") or []):
                    return ctx.make_result(cid, tier, feat, "FAIL", f"{member_toml.parent.name} [{sec}].{dep_name} rustls must set default-features = false and omit ring")

    if not found_any:
        return ctx.make_result(cid, tier, feat, "FAIL", "No rustls dependency found in workspace manifests")
    return ctx.make_result(cid, tier, feat, "PASS", "All rustls manifest declarations enforce default-features = false and omit ring")


def _iter_toml_strings(obj: Any) -> list[str]:
    vals: list[str] = []
    if isinstance(obj, str):
        vals.append(obj)
    elif isinstance(obj, list):
        for item in obj:
            vals.extend(_iter_toml_strings(item))
    elif isinstance(obj, dict):
        for k, v in obj.items():
            vals.append(str(k))
            vals.extend(_iter_toml_strings(v))
    return vals


def check_t2_f7_04(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F7-04", 2, "F7"
    cfg_path = ctx.repo_root / ".cargo" / "config.toml"
    cfg_data, cfg_err = load_toml(cfg_path)
    if cfg_err or cfg_data is None:
        return ctx.make_result(cid, tier, feat, "FAIL", cfg_err or f"Invalid {cfg_path}")

    bad_vals: list[str] = []
    for s in _iter_toml_strings(cfg_data):
        if any(pat in s for pat in ("/nix/store/", "/home/", "/Users/")):
            bad_vals.append(s)

    if bad_vals:
        return ctx.make_result(cid, tier, feat, "FAIL", f".cargo/config.toml contains non-portable machine path(s): {bad_vals}")
    return ctx.make_result(cid, tier, feat, "PASS", ".cargo/config.toml contains zero /nix/store/ or host-specific paths")


def check_t2_f7_05(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F7-05", 2, "F7"
    nix_path = ctx.repo_root / "devenv.nix"
    if not nix_path.is_file():
        return ctx.make_result(cid, tier, feat, "FAIL", f"Missing {nix_path}")
    try:
        summary = parse_nix_file(nix_path.read_text(encoding="utf-8"))
    except (OSError, NixSyntaxError) as exc:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Cannot parse devenv.nix: {exc}")

    def _get_script_text(name: str) -> str:
        toks = summary.top_attrs.get(("scripts", name, "exec")) or summary.top_attrs.get(("scripts", name))
        if not toks:
            return ""
        return extract_nix_string_text(toks, summary.let_bindings, strip_comments=True)

    chk_txt = _get_script_text("check-windows")
    bld_txt = _get_script_text("build-windows")

    chk_ok = bool(re.search(r"\bcargo\s+check\b", chk_txt) and re.search(r"--target(?:=|\s+)x86_64-pc-windows-gnu\b", chk_txt))
    bld_ok = bool(re.search(r"\bcargo\s+build\b", bld_txt) and re.search(r"--target(?:=|\s+)x86_64-pc-windows-gnu\b", bld_txt))
    if not chk_ok or not bld_ok:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"devenv.nix missing valid check-windows ({chk_ok}) or build-windows ({bld_ok}) scripts",
        )
    return ctx.make_result(cid, tier, feat, "PASS", "devenv.nix defines check-windows and build-windows for x86_64-pc-windows-gnu")
