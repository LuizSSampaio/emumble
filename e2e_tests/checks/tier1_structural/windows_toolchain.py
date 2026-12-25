"""Tier 1 Windows cross-toolchain and aws-lc-rs checks (T1-F7-01..T1-F7-04)."""

from __future__ import annotations

import re

from checks.common import (
    CheckContext,
    CheckResult,
    build_metadata_maps,
    extract_nix_list_items,
    extract_nix_string_text,
    iter_dep_specs,
    load_toml,
)
from .linux_toolchain import _load_devenv_summary, _pkg_matches


def check_t1_f7_01(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F7-01", 1, "F7"
    cfg_data, cfg_err = load_toml(ctx.repo_root / ".cargo" / "config.toml")
    if cfg_err or cfg_data is None:
        return ctx.make_result(cid, tier, feat, "FAIL", cfg_err or "Missing .cargo/config.toml")

    target_tbl = cfg_data.get("target")
    mingw_tbl = target_tbl.get("x86_64-pc-windows-gnu") if isinstance(target_tbl, dict) else None
    if not isinstance(mingw_tbl, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", ".cargo/config.toml missing [target.x86_64-pc-windows-gnu]")

    linker = mingw_tbl.get("linker")
    ar = mingw_tbl.get("ar")
    if linker != "x86_64-w64-mingw32-gcc" or ar != "x86_64-w64-mingw32-ar":
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f".cargo/config.toml MinGW settings invalid: linker={linker!r}, ar={ar!r}",
        )
    return ctx.make_result(cid, tier, feat, "PASS", ".cargo/config.toml sets x86_64-pc-windows-gnu MinGW linker and ar")


def check_t1_f7_02(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F7-02", 1, "F7"
    summary, err = _load_devenv_summary(ctx)
    if err or summary is None:
        return ctx.make_result(cid, tier, feat, "FAIL", err or "Cannot parse devenv.nix")

    targets_toks = summary.top_attrs.get(("languages", "rust", "targets")) or []
    targets = extract_nix_list_items(targets_toks, summary.let_bindings)
    if "x86_64-pc-windows-gnu" not in targets:
        return ctx.make_result(cid, tier, feat, "FAIL", f"devenv.nix languages.rust.targets missing x86_64-pc-windows-gnu (got {targets})")

    pkg_toks = summary.top_attrs.get(("packages",)) or []
    pkg_items = extract_nix_list_items(pkg_toks, summary.let_bindings, include_strings=False)
    if not _pkg_matches(pkg_items, r"(?:^|\.)pkgsCross\.(?:mingwW64|mingw-msvcrt-x86_64)\.stdenv\.cc$"):
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            "devenv.nix packages missing pkgsCross.mingwW64.stdenv.cc or pkgsCross.mingw-msvcrt-x86_64.stdenv.cc",
        )

    req_env = (
        "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER",
        "CC_x86_64_pc_windows_gnu",
        "CXX_x86_64_pc_windows_gnu",
        "AR_x86_64_pc_windows_gnu",
    )
    missing_env = [k for k in req_env if ("env", k) not in summary.top_attrs]
    if missing_env:
        return ctx.make_result(cid, tier, feat, "FAIL", f"devenv.nix env missing MinGW variables: {missing_env}")

    has_nasm = _pkg_matches(pkg_items, r"(?:^|\.)nasm$")
    has_prebuilt_nasm = ("env", "AWS_LC_SYS_PREBUILT_NASM") in summary.top_attrs
    if not (has_nasm or has_prebuilt_nasm):
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.nix missing nasm package and/or AWS_LC_SYS_PREBUILT_NASM")

    return ctx.make_result(cid, tier, feat, "PASS", "devenv.nix configures x86_64-pc-windows-gnu target, MinGW CC/CXX/AR/linker, and nasm")


def check_t1_f7_03(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F7-03", 1, "F7"
    found_ffmpeg_dir = False
    found_pkg_cross = False

    summary, _ = _load_devenv_summary(ctx)
    if summary is not None:
        nix_texts: list[str] = []
        for kpath, toks in summary.top_attrs.items():
            if kpath and kpath[0] in ("env", "scripts", "enterShell"):
                nix_texts.append(".".join(kpath) + " " + extract_nix_string_text(toks, summary.let_bindings, strip_comments=True))
        joined = "\n".join(nix_texts)
        if re.search(r"\bFFMPEG_DIR(?:_x86_64_pc_windows_gnu)?\b", joined):
            found_ffmpeg_dir = True
        if re.search(r"\bPKG_CONFIG_ALLOW_CROSS(?:_x86_64_pc_windows_gnu)?\b", joined):
            found_pkg_cross = True

    cfg_data, _ = load_toml(ctx.repo_root / ".cargo" / "config.toml")
    if cfg_data and isinstance(cfg_data.get("env"), dict):
        env_keys = {str(k) for k in cfg_data["env"].keys()}
        if any(k.startswith("FFMPEG_DIR") for k in env_keys):
            found_ffmpeg_dir = True
        if any(k.startswith("PKG_CONFIG_ALLOW_CROSS") for k in env_keys):
            found_pkg_cross = True

    if not (found_ffmpeg_dir and found_pkg_cross):
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"Missing Windows cross-FFmpeg strategy in devenv.nix/.cargo/config.toml (FFMPEG_DIR={found_ffmpeg_dir}, PKG_CONFIG_ALLOW_CROSS={found_pkg_cross})",
        )
    return ctx.make_result(cid, tier, feat, "PASS", "Windows cross-FFmpeg strategy (FFMPEG_DIR + PKG_CONFIG_ALLOW_CROSS) declared")


def check_t1_f7_04(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F7-04", 1, "F7"
    root_toml, root_err = load_toml(ctx.repo_root / "Cargo.toml")
    if root_err or root_toml is None:
        return ctx.make_result(cid, tier, feat, "FAIL", root_err or "Missing root Cargo.toml")

    ws_deps = (root_toml.get("workspace") or {}).get("dependencies") or {}
    ws_rustls_map: dict[str, dict] = {}
    rustls_specs: list[tuple[str, dict]] = []
    if isinstance(ws_deps, dict):
        for wkey, wspec in ws_deps.items():
            if wkey == "rustls" or (isinstance(wspec, dict) and wspec.get("package") == "rustls"):
                if isinstance(wspec, dict):
                    ws_rustls_map[str(wkey)] = wspec
                    rustls_specs.append((f"Cargo.toml:[workspace.dependencies].{wkey}", wspec))
                else:
                    return ctx.make_result(cid, tier, feat, "FAIL", f"[workspace.dependencies].{wkey} must disable default-features: {wspec!r}")

    for member_toml in sorted((ctx.repo_root / "crates").glob("*/Cargo.toml")):
        mdata, merr = load_toml(member_toml)
        if merr or mdata is None:
            return ctx.make_result(cid, tier, feat, "FAIL", merr or f"Invalid TOML in {member_toml}")
        for sec, dep_name, spec in iter_dep_specs(mdata):
            is_renamed_rustls = isinstance(spec, dict) and spec.get("package") == "rustls"
            is_ws_rustls_ref = isinstance(spec, dict) and spec.get("workspace") is True and dep_name in ws_rustls_map
            if dep_name != "rustls" and not is_renamed_rustls and not is_ws_rustls_ref:
                continue
            if isinstance(spec, dict) and spec.get("workspace") is True:
                ws_entry = ws_rustls_map.get(dep_name)
                if ws_entry is None:
                    return ctx.make_result(cid, tier, feat, "FAIL", f"{member_toml} uses {dep_name}.workspace=true without matching [workspace.dependencies] rustls entry")
                merged = dict(ws_entry)
                merged_feats = list(ws_entry.get("features") or []) + list(spec.get("features") or [])
                merged["features"] = merged_feats
                if "default-features" in spec:
                    merged["default-features"] = spec["default-features"]
                rustls_specs.append((f"{member_toml.parent.name}:[{sec}].{dep_name}", merged))
            elif isinstance(spec, dict):
                rustls_specs.append((f"{member_toml.parent.name}:[{sec}].{dep_name}", spec))
            else:
                return ctx.make_result(cid, tier, feat, "FAIL", f"{member_toml.parent.name} rustls spec must disable default-features: {spec!r}")

    if not rustls_specs:
        return ctx.make_result(cid, tier, feat, "FAIL", "No rustls dependency found in workspace manifests")

    for loc, spec in rustls_specs:
        ver = str(spec.get("version", ""))
        if not ver.startswith("0.23"):
            return ctx.make_result(cid, tier, feat, "FAIL", f"{loc} rustls version must be 0.23*, got {ver!r}")
        if spec.get("default-features") is not False:
            return ctx.make_result(cid, tier, feat, "FAIL", f"{loc} rustls must set default-features = false")
        feats = set(spec.get("features") or [])
        if "ring" in feats:
            return ctx.make_result(cid, tier, feat, "FAIL", f"{loc} rustls enables forbidden 'ring' feature")
        if not ({"aws_lc_rs", "aws-lc-rs"} & feats):
            return ctx.make_result(cid, tier, feat, "FAIL", f"{loc} rustls missing 'aws_lc_rs' feature (got {sorted(feats)})")
        missing_req = {"logging", "std", "tls12"} - feats
        if missing_req:
            return ctx.make_result(cid, tier, feat, "FAIL", f"{loc} rustls missing required features: {sorted(missing_req)}")

    meta, meta_err = ctx.get_metadata(no_deps=False)
    if meta_err or meta is None:
        return ctx.make_result(cid, tier, feat, "FAIL", meta_err or "cargo metadata failed")

    id_to_pkg, _, id_to_node = build_metadata_maps(meta)
    rustls_nodes = [
        (id_to_pkg[nid], node)
        for nid, node in id_to_node.items()
        if id_to_pkg.get(nid, {}).get("name") == "rustls"
    ]
    if not rustls_nodes:
        return ctx.make_result(cid, tier, feat, "FAIL", "rustls not resolved in cargo metadata")

    for pkg, node in rustls_nodes:
        if not str(pkg.get("version", "")).startswith("0.23."):
            return ctx.make_result(cid, tier, feat, "FAIL", f"Resolved rustls version is {pkg.get('version')}, expected 0.23.*")
        feats = set(node.get("features", []))
        if "ring" in feats:
            return ctx.make_result(cid, tier, feat, "FAIL", "Resolved rustls node enables 'ring' feature")
        if not ({"aws_lc_rs", "aws-lc-rs"} & feats):
            return ctx.make_result(cid, tier, feat, "FAIL", f"Resolved rustls node missing aws-lc-rs feature: {sorted(feats)}")

    for nid, node in id_to_node.items():
        if id_to_pkg.get(nid, {}).get("name") == "rustls-webpki" and "ring" in (node.get("features") or []):
            return ctx.make_result(cid, tier, feat, "FAIL", "Resolved rustls-webpki node enables 'ring' feature")

    manifest = ctx.repo_root / "Cargo.toml"
    tree = ctx.run(["cargo", "tree", "--manifest-path", str(manifest), "--workspace", "--target", "all", "--prefix", "none"])
    if tree.returncode != 0:
        return ctx.make_result(cid, tier, feat, "FAIL", f"cargo tree --target all failed: {tree.combined}")

    has_aws_lc = False
    for raw_line in tree.stdout.splitlines():
        line = raw_line.strip()
        if re.match(r"^ring\s+v\d+", line):
            return ctx.make_result(cid, tier, feat, "FAIL", f"Active 'ring' dependency found in cargo tree: {line}")
        if re.match(r"^aws-lc-rs\s+v\d+", line):
            has_aws_lc = True

    if not has_aws_lc:
        return ctx.make_result(cid, tier, feat, "FAIL", "aws-lc-rs not active in cargo tree --workspace --target all")

    return ctx.make_result(cid, tier, feat, "PASS", "rustls 0.23 configured with aws_lc_rs (default-features=false) and zero active ring")
