"""Tier 1 structural, toolchain, and CI checks (23 checks)."""

from __future__ import annotations

import re
from pathlib import Path
from typing import Callable

from .common import (
    CheckContext,
    CheckResult,
    DOMAIN_CRATES,
    EXPECTED_WORKSPACE_CRATES,
    NixSyntaxError,
    RUNE_PINNED_REV,
    RUNE_REPO_SUBSTR,
    build_metadata_maps,
    collect_job_env,
    expand_ci_jobs,
    extract_nix_list_items,
    extract_nix_string_text,
    get_yaml_on_section,
    iter_dep_specs,
    load_toml,
    load_yaml_file,
    normalize_shell_commands,
    parse_nix_file,
    parse_shell_cargo_command,
    reachable_pkg_ids,
)


# ---------------------------------------------------------------------------
# F1: Cargo Workspace Separation
# ---------------------------------------------------------------------------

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

    return ctx.make_result(cid, tier, feat, "PASS", f"Workspace checks, emumble-core builds, Cargo.lock pins rune@{RUNE_PINNED_REV[:8]}")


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


# ---------------------------------------------------------------------------
# F3: Domain Service Crate Boundaries
# ---------------------------------------------------------------------------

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


# ---------------------------------------------------------------------------
# F6: Linux Native Toolchain (devenv.nix)
# ---------------------------------------------------------------------------

def _load_devenv_summary(ctx: CheckContext):
    nix_path = ctx.repo_root / "devenv.nix"
    if not nix_path.is_file():
        return None, f"Missing {nix_path}"
    try:
        text = nix_path.read_text(encoding="utf-8")
        return parse_nix_file(text), None
    except (OSError, NixSyntaxError) as exc:
        return None, f"Failed to parse {nix_path}: {exc}"


def _pkg_matches(items: list[str], pattern: str, flags: int = 0) -> bool:
    rx = re.compile(pattern, flags)
    return any(rx.search(item) for item in items)


def check_t1_f6_01(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F6-01", 1, "F6"
    summary, err = _load_devenv_summary(ctx)
    if err or summary is None:
        return ctx.make_result(cid, tier, feat, "FAIL", err or "Cannot parse devenv.nix")

    pkg_toks = summary.top_attrs.get(("packages",))
    if not pkg_toks:
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.nix missing 'packages' attribute")

    items = extract_nix_list_items(pkg_toks, summary.let_bindings, include_strings=False)
    if not _pkg_matches(items, r"(?:^|\.)ffmpeg(?:_\d+)?(?:[-_](?:full|headless))?(?:\.(?:dev|lib|full|headless))?$"):
        return ctx.make_result(cid, tier, feat, "FAIL", f"devenv.nix packages missing ffmpeg dev declaration (items={items})")
    return ctx.make_result(cid, tier, feat, "PASS", "devenv.nix packages declares FFmpeg development support")


def check_t1_f6_02(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F6-02", 1, "F6"
    summary, err = _load_devenv_summary(ctx)
    if err or summary is None:
        return ctx.make_result(cid, tier, feat, "FAIL", err or "Cannot parse devenv.nix")

    pkg_toks = summary.top_attrs.get(("packages",))
    if not pkg_toks:
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.nix missing 'packages' attribute")

    items = extract_nix_list_items(pkg_toks, summary.let_bindings, include_strings=False)
    caps = {
        "pipewire": r"(?:^|\.)(?:lib)?pipewire(?:\.(?:dev|lib))?$",
        "pulseaudio": r"(?:^|\.)(?:lib)?pulseaudio(?:\.(?:dev|lib))?$",
        "alsa-lib": r"(?:^|\.)alsa-lib(?:\.(?:dev|lib))?$",
        "libopus": r"(?:^|\.)(?:lib)?opus(?:\.(?:dev|lib))?$",
        "dbus": r"(?:^|\.)dbus(?:\.(?:dev|lib))?$",
    }
    missing = [name for name, pat in caps.items() if not _pkg_matches(items, pat)]
    if missing:
        return ctx.make_result(cid, tier, feat, "FAIL", f"devenv.nix packages missing Linux audio/IPC packages: {missing}")
    return ctx.make_result(cid, tier, feat, "PASS", "devenv.nix packages includes pipewire, pulseaudio, alsa-lib, libopus, dbus")


def check_t1_f6_03(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F6-03", 1, "F6"
    summary, err = _load_devenv_summary(ctx)
    if err or summary is None:
        return ctx.make_result(cid, tier, feat, "FAIL", err or "Cannot parse devenv.nix")

    pkg_toks = summary.top_attrs.get(("packages",))
    if not pkg_toks:
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.nix missing 'packages' attribute")

    items = extract_nix_list_items(pkg_toks, summary.let_bindings, include_strings=False)
    required_x11 = (
        "libX11",
        "libXext",
        "libXfixes",
        "libXrandr",
        "libXcomposite",
        "libXcursor",
        "libXi",
        "libxcb",
        "wayland",
        "libxkbcommon",
    )
    missing = [
        pkg
        for pkg in required_x11
        if not _pkg_matches(
            items,
            rf"(?:^|\.)(?:xorg\.)?{re.escape(pkg)}(?:\.(?:dev|lib))?$",
            flags=re.IGNORECASE,
        )
    ]
    if missing:
        return ctx.make_result(cid, tier, feat, "FAIL", f"devenv.nix packages missing X11/Wayland packages: {missing}")
    return ctx.make_result(cid, tier, feat, "PASS", "devenv.nix packages includes all 10 required X11/Wayland packages")


def check_t1_f6_04(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F6-04", 1, "F6"
    summary, err = _load_devenv_summary(ctx)
    if err or summary is None:
        return ctx.make_result(cid, tier, feat, "FAIL", err or "Cannot parse devenv.nix")

    pkg_toks = summary.top_attrs.get(("packages",))
    if not pkg_toks:
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.nix missing 'packages' attribute")
    items = extract_nix_list_items(pkg_toks, summary.let_bindings, include_strings=False)

    tool_patterns = {
        "nasm": r"(?:^|\.)nasm$",
        "clang": r"(?:^|\.)(?:llvmPackages(?:_\d+)?\.)?clang(?:\.cc)?$",
        "pkg-config": r"(?:^|\.)pkg-config$",
        "cmake": r"(?:^|\.)cmake$",
        "protobuf": r"(?:^|\.)protobuf(?:_\d+)?$",
    }
    missing_pkgs = [name for name, pat in tool_patterns.items() if not _pkg_matches(items, pat)]
    missing_env = [
        var for var in ("LIBCLANG_PATH", "LD_LIBRARY_PATH") if ("env", var) not in summary.top_attrs
    ]
    if missing_pkgs or missing_env:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"devenv.nix missing build tools/env (pkgs={missing_pkgs}, env={missing_env})",
        )
    return ctx.make_result(cid, tier, feat, "PASS", "devenv.nix declares nasm, clang, pkg-config, cmake, protobuf, LIBCLANG_PATH, LD_LIBRARY_PATH")


def check_t1_f6_05(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F6-05", 1, "F6"
    manifest = ctx.repo_root / "Cargo.toml"
    res = ctx.run(
        ["cargo", "check", "--manifest-path", str(manifest), "--workspace", "--target", "x86_64-unknown-linux-gnu"],
        timeout=240.0,
    )
    if res.returncode != 0:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"cargo check --workspace --target x86_64-unknown-linux-gnu failed (rc={res.returncode})",
            res.combined,
        )
    return ctx.make_result(cid, tier, feat, "PASS", "cargo check --workspace --target x86_64-unknown-linux-gnu passes")


# ---------------------------------------------------------------------------
# F7: Windows Cross-Toolchain & rustls (aws-lc-rs)
# ---------------------------------------------------------------------------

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


# ---------------------------------------------------------------------------
# F8: Cross-Platform GitHub Actions CI (.github/workflows/ci.yml)
# ---------------------------------------------------------------------------

def check_t1_f8_01(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F8-01", 1, "F8"
    ci_path = ctx.repo_root / ".github" / "workflows" / "ci.yml"
    doc, err = load_yaml_file(ctx, ci_path, run_ruby_check=True)
    if err or doc is None:
        return ctx.make_result(cid, tier, feat, "FAIL", err or f"Invalid YAML in {ci_path}")
    if not isinstance(doc, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", f"{ci_path} root YAML must be a mapping")
    return ctx.make_result(cid, tier, feat, "PASS", ".github/workflows/ci.yml exists and parses as valid YAML")


def check_t1_f8_02(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F8-02", 1, "F8"
    ci_path = ctx.repo_root / ".github" / "workflows" / "ci.yml"
    doc, err = load_yaml_file(ctx, ci_path, run_ruby_check=False)
    if err or not isinstance(doc, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", err or f"Cannot parse {ci_path}")

    on_val = get_yaml_on_section(doc)
    triggers: set[str] = set()
    if isinstance(on_val, dict):
        triggers = {str(k) for k in on_val.keys()}
    elif isinstance(on_val, list):
        triggers = {str(x) for x in on_val}
    elif isinstance(on_val, str):
        triggers = {on_val}

    missing = [t for t in ("push", "pull_request") if t not in triggers]
    if missing:
        return ctx.make_result(cid, tier, feat, "FAIL", f"ci.yml 'on:' missing triggers {missing} (found {sorted(triggers)})")
    return ctx.make_result(cid, tier, feat, "PASS", "ci.yml configures both push and pull_request workflow triggers")


def check_t1_f8_03(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F8-03", 1, "F8"
    ci_path = ctx.repo_root / ".github" / "workflows" / "ci.yml"
    doc, err = load_yaml_file(ctx, ci_path, run_ruby_check=False)
    if err or not isinstance(doc, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", err or f"Cannot parse {ci_path}")

    jobs = expand_ci_jobs(doc)
    if not jobs:
        return ctx.make_result(cid, tier, feat, "FAIL", "ci.yml defines no jobs")

    deny_rx = re.compile(r"(?:^|[\s\"'=\x1f])(?:-D[\s\x1f]*warnings\b|--deny(?:=|\s|\x1f)warnings\b)")
    has_fmt = False
    has_clippy = False
    has_test = False
    for job in jobs:
        for step in job.get("steps") or []:
            if not isinstance(step, dict):
                continue
            run_str = step.get("run")
            if not isinstance(run_str, str):
                continue
            env_map = collect_job_env(doc, job, step)
            for cmd in normalize_shell_commands(run_str):
                parsed = parse_shell_cargo_command(cmd)
                if parsed is None:
                    continue
                inline_env, subcmd, args_str = parsed
                args_before_dd = re.split(r"(?:^|\s)--(?:\s|$)", args_str, maxsplit=1)[0]
                if subcmd == "fmt" and re.search(r"(?:^|\s)--check(?:\s|$)", args_str):
                    has_fmt = True
                if subcmd == "clippy":
                    rustflags = inline_env["RUSTFLAGS"] if "RUSTFLAGS" in inline_env else env_map.get("RUSTFLAGS", "")
                    enc_flags = (
                        inline_env["CARGO_ENCODED_RUSTFLAGS"]
                        if "CARGO_ENCODED_RUSTFLAGS" in inline_env
                        else env_map.get("CARGO_ENCODED_RUSTFLAGS", "")
                    )
                    if (
                        re.search(r"(?:^|\s)--workspace(?:\s|$)", args_before_dd)
                        and re.search(r"(?:^|\s)--all-targets(?:\s|$)", args_before_dd)
                        and (deny_rx.search(args_str) or deny_rx.search(rustflags) or deny_rx.search(enc_flags))
                    ):
                        has_clippy = True
                if subcmd == "test" and re.search(r"(?:^|\s)--workspace(?:\s|$)", args_before_dd):
                    has_test = True

    missing = []
    if not has_fmt:
        missing.append("cargo fmt --check")
    if not has_clippy:
        missing.append("cargo clippy --workspace --all-targets -- -D warnings")
    if not has_test:
        missing.append("cargo test --workspace")
    if missing:
        return ctx.make_result(cid, tier, feat, "FAIL", f"ci.yml missing required Cargo CI command(s): {missing}")
    return ctx.make_result(cid, tier, feat, "PASS", "ci.yml executes cargo fmt --check, clippy --workspace --all-targets -D warnings, and test --workspace")


def check_t1_f8_04(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F8-04", 1, "F8"
    ci_path = ctx.repo_root / ".github" / "workflows" / "ci.yml"
    doc, err = load_yaml_file(ctx, ci_path, run_ruby_check=False)
    if err or not isinstance(doc, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", err or f"Cannot parse {ci_path}")

    jobs = expand_ci_jobs(doc)
    has_linux = False
    has_windows = False

    for job in jobs:
        runs_on = job.get("runs-on")
        runs_on_str = " ".join(str(x) for x in runs_on) if isinstance(runs_on, list) else str(runs_on or "")
        runs_on_low = runs_on_str.lower()
        steps = job.get("steps") or []
        for step in steps:
            if not (isinstance(step, dict) and isinstance(step.get("run"), str)):
                continue
            for cmd in normalize_shell_commands(step["run"]):
                parsed = parse_shell_cargo_command(cmd)
                if parsed is None:
                    continue
                _, subcmd, args_str = parsed
                if subcmd not in ("check", "build", "test", "clippy"):
                    continue
                has_win_target = re.search(r"--target(?:=|\s+)x86_64-pc-windows-gnu\b", args_str) is not None
                has_linux_target = re.search(r"--target(?:=|\s+)x86_64-unknown-linux-gnu\b", args_str) is not None
                if ("ubuntu" in runs_on_low or "linux" in runs_on_low) and (has_linux_target or not has_win_target):
                    has_linux = True
                if has_win_target and subcmd in ("check", "build", "clippy"):
                    has_windows = True
                elif "windows" in runs_on_low:
                    has_windows = True

    if not has_linux or not has_windows:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"ci.yml missing Linux or Windows check/build job (has_linux={has_linux}, has_windows={has_windows})",
        )
    return ctx.make_result(cid, tier, feat, "PASS", "ci.yml includes both Linux and Windows check/build jobs")


def check_t1_f8_05(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T1-F8-05", 1, "F8"
    manifest = ctx.repo_root / "Cargo.toml"
    steps = [
        ("fmt", ["cargo", "fmt", "--manifest-path", str(manifest), "--all", "--check"]),
        ("clippy", ["cargo", "clippy", "--manifest-path", str(manifest), "--workspace", "--all-targets", "--", "-D", "warnings"]),
        ("test", ["cargo", "test", "--manifest-path", str(manifest), "--workspace"]),
        ("check-linux", ["cargo", "check", "--manifest-path", str(manifest), "--workspace", "--target", "x86_64-unknown-linux-gnu"]),
    ]
    failures: list[str] = []
    for label, cmd in steps:
        res = ctx.run(cmd, timeout=240.0)
        if res.returncode != 0:
            failures.append(f"{label} (rc={res.returncode}): {res.combined}")
    if failures:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"Local CI suite failed on {len(failures)} step(s): {[f.split(' ')[0] for f in failures]}",
            "\n---\n".join(failures),
        )
    return ctx.make_result(cid, tier, feat, "PASS", "Local CI suite (fmt, clippy, test, check --target x86_64-unknown-linux-gnu) passes")


CHECKS: list[tuple[str, Callable[[CheckContext], CheckResult]]] = [
    ("T1-F1-01", check_t1_f1_01),
    ("T1-F1-02", check_t1_f1_02),
    ("T1-F1-03", check_t1_f1_03),
    ("T1-F1-04", check_t1_f1_04),
    ("T1-F1-05", check_t1_f1_05),
    ("T1-F3-01", check_t1_f3_01),
    ("T1-F3-02", check_t1_f3_02),
    ("T1-F3-03", check_t1_f3_03),
    ("T1-F3-05", check_t1_f3_05),
    ("T1-F6-01", check_t1_f6_01),
    ("T1-F6-02", check_t1_f6_02),
    ("T1-F6-03", check_t1_f6_03),
    ("T1-F6-04", check_t1_f6_04),
    ("T1-F6-05", check_t1_f6_05),
    ("T1-F7-01", check_t1_f7_01),
    ("T1-F7-02", check_t1_f7_02),
    ("T1-F7-03", check_t1_f7_03),
    ("T1-F7-04", check_t1_f7_04),
    ("T1-F8-01", check_t1_f8_01),
    ("T1-F8-02", check_t1_f8_02),
    ("T1-F8-03", check_t1_f8_03),
    ("T1-F8-04", check_t1_f8_04),
    ("T1-F8-05", check_t1_f8_05),
]


def run_all(ctx: CheckContext) -> list[CheckResult]:
    return [fn(ctx) for _, fn in CHECKS]
