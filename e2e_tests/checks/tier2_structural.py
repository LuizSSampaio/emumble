"""Tier 2 boundary, negative, and invariant checks (22 checks)."""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any, Callable

from .common import (
    CheckContext,
    CheckResult,
    DOMAIN_CRATES,
    NixSyntaxError,
    build_metadata_maps,
    collect_crate_src_files,
    collect_job_env,
    expand_ci_jobs,
    extract_nix_list_items,
    extract_nix_string_text,
    find_resolve_cycles,
    find_ungated_unsafe_and_extern,
    get_yaml_on_section,
    is_module_gated_by_parent,
    iter_dep_specs,
    load_toml,
    load_yaml_file,
    make_headless_env,
    module_prefix_for_file,
    normalize_shell_commands,
    parse_nix_file,
    parse_shell_cargo_command,
    reachable_pkg_ids,
    split_shell_clauses,
    strip_rust_cfg_test_blocks,
    strip_rust_comments_and_strings,
    strip_shell_comments,
)


# ---------------------------------------------------------------------------
# F1: Workspace Boundaries, Cycles, Env Safety, Isolation
# ---------------------------------------------------------------------------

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


def _split_rust_use_items(inner: str) -> list[str]:
    items: list[str] = []
    cur: list[str] = []
    depth = 0
    for ch in inner:
        if ch == "{":
            depth += 1
            cur.append(ch)
        elif ch == "}":
            depth = max(0, depth - 1)
            cur.append(ch)
        elif ch == "," and depth == 0:
            piece = "".join(cur).strip()
            if piece:
                items.append(piece)
            cur.clear()
        else:
            cur.append(ch)
    tail = "".join(cur).strip()
    if tail:
        items.append(tail)
    return items


def _expand_rust_use_tree(
    expr: str,
    prefix: tuple[str, ...],
    line_no: int,
    out: list[tuple[int, tuple[str, ...], str | None, bool]],
) -> None:
    s = expr.strip()
    if not s:
        return
    if s.startswith("::"):
        s = s[2:].strip()
    brace_pos = s.find("{")
    if brace_pos != -1:
        end_pos = s.rfind("}")
        if end_pos <= brace_pos:
            return
        head = s[:brace_pos].strip()
        if head.endswith("::"):
            head = head[:-2].strip()
        head_parts = tuple(p.strip() for p in head.split("::") if p.strip()) if head else ()
        inner = s[brace_pos + 1 : end_pos]
        for child in _split_rust_use_items(inner):
            _expand_rust_use_tree(child, prefix + head_parts, line_no, out)
        return

    alias: str | None = None
    m_as = re.match(r"^(.*?)\s+as\s+([A-Za-z_][A-Za-z0-9_]*)\s*$", s, re.DOTALL)
    if m_as:
        s = m_as.group(1).strip()
        alias = m_as.group(2)
    parts = [p.strip() for p in s.split("::") if p.strip()]
    if not parts:
        return
    if parts[-1] == "*":
        out.append((line_no, prefix + tuple(parts[:-1]), None, True))
    elif parts[-1] == "self":
        out.append((line_no, prefix + tuple(parts[:-1]), alias, False))
    else:
        out.append((line_no, prefix + tuple(parts), alias, False))


def _parse_rust_use_trees(cleaned: str) -> list[tuple[int, tuple[str, ...], str | None, bool]]:
    entries: list[tuple[int, tuple[str, ...], str | None, bool]] = []
    n = len(cleaned)
    for m in re.finditer(r"(?<![\w#.:])use\s+", cleaned):
        start = m.end()
        line_no = cleaned.count("\n", 0, m.start()) + 1
        depth = 0
        j = start
        while j < n:
            ch = cleaned[j]
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
                if depth < 0:
                    j = n
                    break
            elif ch == ";" and depth == 0:
                break
            j += 1
        if j < n and cleaned[j] == ";":
            _expand_rust_use_tree(cleaned[start:j], (), line_no, entries)
    return entries


def check_t2_f1_03(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F1-03", 2, "F1"
    crates_dir = ctx.repo_root / "crates"
    if not crates_dir.is_dir():
        return ctx.make_result(cid, tier, feat, "FAIL", f"Missing crates directory at {crates_dir}")

    rs_files: list[Path] = []
    for crate_dir in sorted(crates_dir.iterdir()):
        if not crate_dir.is_dir():
            continue
        for sub in ("src", "tests"):
            sub_dir = crate_dir / sub
            if sub_dir.is_dir():
                rs_files.extend(sorted(sub_dir.rglob("*.rs")))

    if not rs_files:
        return ctx.make_result(cid, tier, feat, "FAIL", "No Rust source/test files found under crates/*/{src,tests}")

    findings: list[str] = []
    for path in rs_files:
        try:
            raw = path.read_text(encoding="utf-8")
        except OSError as exc:
            return ctx.make_result(cid, tier, feat, "FAIL", f"Cannot read {path}: {exc}")

        rel = path.relative_to(ctx.repo_root)
        cleaned = strip_rust_comments_and_strings(raw)
        env_aliases: set[str] = {"env"}
        fn_aliases: set[str] = set()
        for line_no, use_path, alias, is_glob in _parse_rust_use_trees(cleaned):
            if alias == "_":
                continue
            if use_path in (("std", "env"), ("env",)):
                if is_glob:
                    fn_aliases.update(("set_var", "remove_var"))
                else:
                    env_aliases.add(alias if alias else use_path[-1])
            elif not is_glob and use_path in (
                ("std", "env", "set_var"),
                ("std", "env", "remove_var"),
                ("env", "set_var"),
                ("env", "remove_var"),
            ):
                findings.append(f"{rel}:{line_no}: use {'::'.join(use_path)}")
                fn_aliases.add(alias if alias else use_path[-1])

        patterns = [r"\b(?:std\s*::\s*)?env\s*::\s*(?:set_var|remove_var)\b"]
        extra_env_aliases = sorted(a for a in env_aliases if a != "env")
        if extra_env_aliases:
            env_alt = "|".join(re.escape(a) for a in extra_env_aliases)
            patterns.append(rf"\b(?:{env_alt})\s*::\s*(?:set_var|remove_var)\b")
        if fn_aliases:
            fn_alt = "|".join(re.escape(a) for a in sorted(fn_aliases))
            patterns.append(rf"(?<![.\w:])(?:{fn_alt})\s*\(")

        for pat in patterns:
            for m in re.finditer(pat, cleaned):
                line_no = cleaned.count("\n", 0, m.start()) + 1
                findings.append(f"{rel}:{line_no}: {m.group(0).strip()}")

    if findings:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"Forbidden env::set_var/remove_var usage in {len(set(findings))} location(s)",
            "\n".join(sorted(set(findings))),
        )
    return ctx.make_result(cid, tier, feat, "PASS", f"Zero env::set_var/remove_var usages across {len(rs_files)} Rust files")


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

    import tempfile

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


# ---------------------------------------------------------------------------
# F3: Domain Runtime Code Hygiene & Isolation
# ---------------------------------------------------------------------------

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


# ---------------------------------------------------------------------------
# F6: Nix / Devenv Boundary & Lock Consistency
# ---------------------------------------------------------------------------

def check_t2_f6_01(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F6-01", 2, "F6"
    nix_path = ctx.repo_root / "devenv.nix"
    if not nix_path.is_file():
        return ctx.make_result(cid, tier, feat, "FAIL", f"Missing {nix_path}")
    try:
        text = nix_path.read_text(encoding="utf-8")
        summary = parse_nix_file(text)
    except (OSError, NixSyntaxError) as exc:
        return ctx.make_result(cid, tier, feat, "FAIL", f"devenv.nix failed Nix structural validation: {exc}")

    if not summary.has_lambda_header or not summary.has_top_attrset or not summary.top_attrs:
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.nix must define a Nix function returning a non-empty attribute set")

    nix_inst = ctx.which("nix-instantiate")
    if nix_inst:
        res = ctx.run([nix_inst, "--parse", str(nix_path)], timeout=30.0)
        if res.returncode != 0:
            return ctx.make_result(cid, tier, feat, "FAIL", f"nix-instantiate --parse failed: {res.combined}")
    return ctx.make_result(cid, tier, feat, "PASS", "devenv.nix passes structural Nix lexing/parsing validation")


def check_t2_f6_02(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F6-02", 2, "F6"
    nix_path = ctx.repo_root / "devenv.nix"
    if not nix_path.is_file():
        return ctx.make_result(cid, tier, feat, "FAIL", f"Missing {nix_path}")
    try:
        summary = parse_nix_file(nix_path.read_text(encoding="utf-8"))
    except (OSError, NixSyntaxError) as exc:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Cannot parse devenv.nix: {exc}")

    targets = extract_nix_list_items(summary.top_attrs.get(("languages", "rust", "targets")) or [], summary.let_bindings)
    comps = set(extract_nix_list_items(summary.top_attrs.get(("languages", "rust", "components")) or [], summary.let_bindings))
    req_comps = {"rustc", "cargo", "clippy", "rustfmt"}
    missing_comps = sorted(req_comps - comps)
    if "x86_64-unknown-linux-gnu" not in targets or missing_comps:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"devenv.nix languages.rust invalid (targets={targets}, missing_components={missing_comps})",
        )
    return ctx.make_result(cid, tier, feat, "PASS", "devenv.nix configures x86_64-unknown-linux-gnu and rustc/cargo/clippy/rustfmt")


def check_t2_f6_03(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F6-03", 2, "F6"
    nix_path = ctx.repo_root / "devenv.nix"
    if not nix_path.is_file():
        return ctx.make_result(cid, tier, feat, "FAIL", f"Missing {nix_path}")
    try:
        summary = parse_nix_file(nix_path.read_text(encoding="utf-8"))
    except (OSError, NixSyntaxError) as exc:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Cannot parse devenv.nix: {exc}")

    ld_toks = summary.top_attrs.get(("env", "LD_LIBRARY_PATH"))
    if not ld_toks:
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.nix env.LD_LIBRARY_PATH is missing")

    items = extract_nix_list_items(ld_toks, summary.let_bindings, include_strings=False)
    req_patterns = {
        "pulseaudio": r"(?:^|\.)(?:lib)?pulseaudio$",
        "alsa-lib": r"(?:^|\.)alsa-lib$",
        "vulkan-loader": r"(?:^|\.)vulkan-loader$",
        "libGL": r"(?:^|\.)libGL$",
        "wayland": r"(?:^|\.)wayland$",
        "libxkbcommon": r"(?:^|\.)libxkbcommon$",
        "libX11": r"(?i)(?:^|\.)(?:xorg\.)?libX11$",
        "libxcb": r"(?i)(?:^|\.)(?:xorg\.)?libxcb$",
    }
    missing = [name for name, pat in req_patterns.items() if not any(re.search(pat, it) for it in items)]
    if missing:
        return ctx.make_result(cid, tier, feat, "FAIL", f"devenv.nix LD_LIBRARY_PATH missing runtime libraries: {missing}")
    return ctx.make_result(cid, tier, feat, "PASS", "devenv.nix env.LD_LIBRARY_PATH covers required runtime audio, GPU, and display libraries")


def check_t2_f6_04(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F6-04", 2, "F6"
    nix_path = ctx.repo_root / "devenv.nix"
    if not nix_path.is_file():
        return ctx.make_result(cid, tier, feat, "FAIL", f"Missing {nix_path}")
    try:
        summary = parse_nix_file(nix_path.read_text(encoding="utf-8"))
    except (OSError, NixSyntaxError) as exc:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Cannot parse devenv.nix: {exc}")

    enter_toks = summary.top_attrs.get(("enterTest",))
    if not enter_toks:
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.nix missing enterTest script")

    text = extract_nix_string_text(enter_toks, summary.let_bindings, strip_comments=True)
    if not text.strip():
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.nix enterTest is empty")

    checks = {
        "compiler(rustc/cargo)": r"\b(?:rustc|cargo)\b",
        "pkg-config": r"\bpkg-config\b",
        "x86_64-w64-mingw32-gcc": r"\bx86_64-w64-mingw32-gcc\b",
        "protoc/protobuf": r"\b(?:protoc|protobuf)\b",
        "nasm": r"\bnasm\b",
    }
    missing = [label for label, pat in checks.items() if not re.search(pat, text)]
    if missing:
        return ctx.make_result(cid, tier, feat, "FAIL", f"devenv.nix enterTest missing checks for: {missing}")
    return ctx.make_result(cid, tier, feat, "PASS", "devenv.nix enterTest verifies compiler, pkg-config, mingw gcc, protoc, and nasm")


def check_t2_f6_05(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F6-05", 2, "F6"
    yaml_path = ctx.repo_root / "devenv.yaml"
    lock_path = ctx.repo_root / "devenv.lock"
    yaml_doc, yaml_err = load_yaml_file(ctx, yaml_path, run_ruby_check=False)
    if yaml_err or not isinstance(yaml_doc, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", yaml_err or "devenv.yaml invalid")

    inputs = yaml_doc.get("inputs")
    if not isinstance(inputs, dict) or not inputs:
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.yaml missing non-empty 'inputs' mapping")

    if not lock_path.is_file():
        return ctx.make_result(cid, tier, feat, "FAIL", f"Missing {lock_path}")
    try:
        lock_doc = json.loads(lock_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        return ctx.make_result(cid, tier, feat, "FAIL", f"Invalid devenv.lock JSON: {exc}")

    if not isinstance(lock_doc, dict) or not isinstance(lock_doc.get("version"), int) or lock_doc["version"] < 7:
        return ctx.make_result(cid, tier, feat, "FAIL", f"devenv.lock invalid or unsupported version: {lock_doc.get('version') if isinstance(lock_doc, dict) else None!r}")

    nodes = lock_doc.get("nodes")
    root_key = lock_doc.get("root", "root")
    if not isinstance(nodes, dict) or root_key not in nodes or not isinstance(nodes[root_key], dict):
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.lock missing nodes or root node")
    root_inputs = nodes[root_key].get("inputs")
    if not isinstance(root_inputs, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", "devenv.lock root node missing inputs mapping")

    for inp_name in inputs:
        if str(inp_name) not in root_inputs:
            return ctx.make_result(cid, tier, feat, "FAIL", f"devenv.yaml input {inp_name!r} missing from devenv.lock root inputs")
        target_node = root_inputs[str(inp_name)]
        if isinstance(target_node, list):
            return ctx.make_result(cid, tier, feat, "FAIL", f"Top-level input {inp_name!r} unexpectedly points to path list {target_node!r}")
        node_obj = nodes.get(str(target_node))
        if not isinstance(node_obj, dict) or not isinstance(node_obj.get("locked"), dict) or not node_obj["locked"]:
            return ctx.make_result(cid, tier, feat, "FAIL", f"devenv.lock node {target_node!r} for input {inp_name!r} lacks non-empty 'locked' entry")

    return ctx.make_result(cid, tier, feat, "PASS", "devenv.yaml and devenv.lock input references are consistent")


# ---------------------------------------------------------------------------
# F7: Negative ring, default-features=false, portable .cargo/config.toml, scripts
# ---------------------------------------------------------------------------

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


# ---------------------------------------------------------------------------
# F8: Strict GitHub Actions CI Negative / Corner Checks
# ---------------------------------------------------------------------------

def check_t2_f8_01(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F8-01", 2, "F8"
    ci_path = ctx.repo_root / ".github" / "workflows" / "ci.yml"
    doc, err = load_yaml_file(ctx, ci_path, run_ruby_check=True)
    if err or not isinstance(doc, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", err or f"Invalid YAML mapping in {ci_path}")

    if get_yaml_on_section(doc) is None:
        return ctx.make_result(cid, tier, feat, "FAIL", "ci.yml missing top-level 'on:' trigger")

    jobs = doc.get("jobs")
    if not isinstance(jobs, dict) or not jobs:
        return ctx.make_result(cid, tier, feat, "FAIL", "ci.yml missing non-empty 'jobs' mapping")

    for job_name, job_cfg in jobs.items():
        if not isinstance(job_cfg, dict):
            return ctx.make_result(cid, tier, feat, "FAIL", f"ci.yml job {job_name!r} must be a mapping")
        runs_on = job_cfg.get("runs-on")
        if not runs_on or (isinstance(runs_on, str) and not runs_on.strip()):
            return ctx.make_result(cid, tier, feat, "FAIL", f"ci.yml job {job_name!r} missing 'runs-on'")
        steps = job_cfg.get("steps")
        if not isinstance(steps, list) or not steps:
            return ctx.make_result(cid, tier, feat, "FAIL", f"ci.yml job {job_name!r} missing non-empty 'steps' list")
        for idx, step in enumerate(steps):
            if not isinstance(step, dict) or ("uses" not in step and "run" not in step):
                return ctx.make_result(cid, tier, feat, "FAIL", f"ci.yml job {job_name!r} step {idx} must be a dict with 'uses' or 'run'")

    return ctx.make_result(cid, tier, feat, "PASS", "ci.yml passes strict workflow structure validation")


def _is_truthy_coe(val: Any) -> bool:
    if val is True:
        return True
    if isinstance(val, str):
        low = val.strip().lower()
        if low == "true":
            return True
        if re.fullmatch(r"\$\{\{\s*(?:['\"]?true['\"]?)\s*\}\}", low):
            return True
    return False


def _find_continue_on_error(obj: Any, path: str = "") -> list[str]:
    hits: list[str] = []
    if isinstance(obj, dict):
        for k, v in obj.items():
            cur = f"{path}.{k}" if path else str(k)
            if str(k) == "continue-on-error" and _is_truthy_coe(v):
                hits.append(f"{cur}={v!r}")
            hits.extend(_find_continue_on_error(v, cur))
    elif isinstance(obj, list):
        for idx, item in enumerate(obj):
            hits.extend(_find_continue_on_error(item, f"{path}[{idx}]"))
    return hits


_SET_PLUS_E_RE = re.compile(r"^set\s+(?:[^#;|&]*\s)?(?:\+[A-Za-z]*e|\+o\s+errexit)(?:\s|$)")
_CARGO_MASK_SUBCMDS = frozenset({"fmt", "clippy", "test", "check", "build"})
_FORBIDDEN_LINT_FLAG_RE = re.compile(
    r"(?:^|[\s\"'=\x1f])(?:-A[\s\x1f]*warnings\b|--allow(?:=|\s|\x1f)warnings\b|--cap-lints(?:[\s\x1f]+|=)allow\b)"
)
_DENY_WARNINGS_RE = re.compile(
    r"(?:^|[\s\"'=\x1f])(?:-D[\s\x1f]*warnings\b|--deny(?:=|\s|\x1f)warnings\b)"
)


def _strip_outer_parens(text: str) -> str:
    s = text.strip()
    while s.startswith("(") and s.endswith(")"):
        depth = 0
        matched = True
        for i, ch in enumerate(s):
            if ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
                if depth == 0 and i != len(s) - 1:
                    matched = False
                    break
        if matched and depth == 0:
            s = s[1:-1].strip()
        else:
            break
    return s


def check_t2_f8_02(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F8-02", 2, "F8"
    ci_path = ctx.repo_root / ".github" / "workflows" / "ci.yml"
    doc, err = load_yaml_file(ctx, ci_path, run_ruby_check=False)
    if err or not isinstance(doc, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", err or f"Cannot parse {ci_path}")

    coe_hits = _find_continue_on_error(doc)
    for job in expand_ci_jobs(doc):
        coe_hits.extend(_find_continue_on_error(job, f"expanded[{job.get('_job_name', '?')}]"))
    if coe_hits:
        return ctx.make_result(cid, tier, feat, "FAIL", f"ci.yml sets continue-on-error=true at {sorted(set(coe_hits))}")

    mask_hits: list[str] = []
    for job in expand_ci_jobs(doc):
        jname = job.get("_job_name", "?")
        for step in job.get("steps") or []:
            if not (isinstance(step, dict) and isinstance(step.get("run"), str)):
                continue
            clauses = split_shell_clauses(step["run"])
            for idx, (clause, op) in enumerate(clauses):
                if _SET_PLUS_E_RE.match(clause):
                    mask_hits.append(f"{jname}: {clause}")
                    continue
                parsed = parse_shell_cargo_command(clause)
                if parsed is None or parsed[1] not in _CARGO_MASK_SUBCMDS or idx + 1 >= len(clauses):
                    continue
                nxt = _strip_outer_parens(clauses[idx + 1][0])
                if op == "||":
                    if nxt.startswith("{"):
                        if re.search(r"(?:^|[;&])\s*(?:true|:|exit(?:\s+0)?)(?:\s|[;}]|$)", nxt) or not re.search(
                            r"\bexit\s+[1-9]\d*", nxt
                        ):
                            mask_hits.append(f"{jname}: {clause} || {nxt}")
                    elif re.match(r"^(?:true\b|:(?:\s|$)|exit(?:\s+0)?(?:\s|$)|echo\b|printf\b|return\s+0(?:\s|$))", nxt):
                        mask_hits.append(f"{jname}: {clause} || {nxt}")
                elif op == ";" and re.match(r"^(?:true\b|exit(?:\s+0)?(?:\s|$))", nxt):
                    mask_hits.append(f"{jname}: {clause}; {nxt}")

    if mask_hits:
        return ctx.make_result(cid, tier, feat, "FAIL", f"ci.yml masks Cargo failures: {mask_hits}")
    return ctx.make_result(cid, tier, feat, "PASS", "ci.yml has zero continue-on-error: true or failure-masking shell clauses")


def check_t2_f8_03(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F8-03", 2, "F8"
    ci_path = ctx.repo_root / ".github" / "workflows" / "ci.yml"
    doc, err = load_yaml_file(ctx, ci_path, run_ruby_check=False)
    if err or not isinstance(doc, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", err or f"Cannot parse {ci_path}")

    cross_jobs: list[dict[str, Any]] = []
    for job in expand_ci_jobs(doc):
        steps = job.get("steps") or []
        has_mingw_cargo = False
        for step in steps:
            if isinstance(step, dict) and isinstance(step.get("run"), str):
                for cmd in normalize_shell_commands(step["run"]):
                    parsed = parse_shell_cargo_command(cmd)
                    if (
                        parsed is not None
                        and parsed[1] in ("check", "build", "clippy")
                        and re.search(r"--target(?:=|\s+)x86_64-pc-windows-gnu\b", parsed[2])
                    ):
                        has_mingw_cargo = True
                        break
            if has_mingw_cargo:
                break
        if has_mingw_cargo:
            cross_jobs.append(job)

    if not cross_jobs:
        return ctx.make_result(cid, tier, feat, "FAIL", "ci.yml missing x86_64-pc-windows-gnu cross-compile job")

    for job in cross_jobs:
        jname = job.get("_job_name", "?")
        step_texts: list[str] = []
        has_target_setup = False
        has_mingw_pkg = False
        has_nasm = False

        job_env = collect_job_env(doc, job)
        if str(job_env.get("AWS_LC_SYS_PREBUILT_NASM", "")).strip().lower() in ("1", "true", "yes"):
            has_nasm = True

        for step in job.get("steps") or []:
            if not isinstance(step, dict):
                continue
            step_env = collect_job_env(doc, job, step)
            if str(step_env.get("AWS_LC_SYS_PREBUILT_NASM", "")).strip().lower() in ("1", "true", "yes"):
                has_nasm = True

            if isinstance(step.get("run"), str):
                clean_run = strip_shell_comments(re.sub(r"\\\r?\n", " ", step["run"]))
                step_texts.append(clean_run)
            with_tbl = step.get("with")
            if isinstance(with_tbl, dict):
                for wk, wv in with_tbl.items():
                    wstr = str(wv)
                    step_texts.append(f"{wk}={wstr}")
                    if "x86_64-pc-windows-gnu" in wstr:
                        has_target_setup = True

        combined = "\n".join(step_texts)
        if re.search(r"rustup\s+target\s+add\b[^\n]*x86_64-pc-windows-gnu", combined):
            has_target_setup = True
        if re.search(r"(?:mingw-w64|gcc-mingw-w64(?:-x86-64)?|x86_64-w64-mingw32-gcc)", combined):
            has_mingw_pkg = True
        if re.search(r"\bnasm\b", combined) or re.search(
            r"\bAWS_LC_SYS_PREBUILT_NASM=(?:['\"]?)(?:1|true|yes)(?:['\"]?)\b", combined, re.IGNORECASE
        ):
            has_nasm = True

        missing = []
        if not has_target_setup:
            missing.append("rustup target x86_64-pc-windows-gnu")
        if not has_mingw_pkg:
            missing.append("mingw-w64 compiler")
        if not has_nasm:
            missing.append("nasm / AWS_LC_SYS_PREBUILT_NASM")
        if missing:
            return ctx.make_result(cid, tier, feat, "FAIL", f"ci.yml cross job {jname!r} missing: {missing}")

    return ctx.make_result(cid, tier, feat, "PASS", "ci.yml Windows cross-compile job configures x86_64-pc-windows-gnu, MinGW, and NASM")


def _scan_env_for_forbidden_lints(env_obj: Any, location: str, hits: list[str]) -> None:
    if not isinstance(env_obj, dict):
        return
    for ek, ev in env_obj.items():
        if isinstance(ev, str) and _FORBIDDEN_LINT_FLAG_RE.search(ev):
            hits.append(f"{location}.env.{ek}={ev!r}")


def check_t2_f8_04(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F8-04", 2, "F8"
    ci_path = ctx.repo_root / ".github" / "workflows" / "ci.yml"
    doc, err = load_yaml_file(ctx, ci_path, run_ruby_check=False)
    if err or not isinstance(doc, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", err or f"Cannot parse {ci_path}")

    forbidden_hits: list[str] = []
    _scan_env_for_forbidden_lints(doc.get("env"), "workflow", forbidden_hits)

    clippy_cmds = 0
    bad_clippy: list[str] = []
    for job in expand_ci_jobs(doc):
        jname = job.get("_job_name", "?")
        _scan_env_for_forbidden_lints(job.get("env"), f"job[{jname}]", forbidden_hits)
        for sidx, step in enumerate(job.get("steps") or []):
            if not isinstance(step, dict):
                continue
            _scan_env_for_forbidden_lints(step.get("env"), f"job[{jname}].step[{sidx}]", forbidden_hits)
            if not isinstance(step.get("run"), str):
                continue
            env_map = collect_job_env(doc, job, step)
            for cmd in normalize_shell_commands(step["run"]):
                if _FORBIDDEN_LINT_FLAG_RE.search(cmd):
                    forbidden_hits.append(f"job[{jname}].step[{sidx}]: {cmd}")
                parsed = parse_shell_cargo_command(cmd)
                if parsed is None or parsed[1] != "clippy":
                    continue
                inline_env, _, args_str = parsed
                clippy_cmds += 1
                rustflags = inline_env["RUSTFLAGS"] if "RUSTFLAGS" in inline_env else env_map.get("RUSTFLAGS", "")
                enc_flags = (
                    inline_env["CARGO_ENCODED_RUSTFLAGS"]
                    if "CARGO_ENCODED_RUSTFLAGS" in inline_env
                    else env_map.get("CARGO_ENCODED_RUSTFLAGS", "")
                )
                if not (_DENY_WARNINGS_RE.search(args_str) or _DENY_WARNINGS_RE.search(rustflags) or _DENY_WARNINGS_RE.search(enc_flags)):
                    bad_clippy.append(cmd)

    if forbidden_hits:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"ci.yml contains forbidden -A/--allow warnings or --cap-lints allow flag: {sorted(set(forbidden_hits))}",
        )
    if clippy_cmds == 0:
        return ctx.make_result(cid, tier, feat, "FAIL", "ci.yml contains no cargo clippy invocation")
    if bad_clippy:
        return ctx.make_result(cid, tier, feat, "FAIL", f"ci.yml cargo clippy invocation(s) missing -D warnings: {bad_clippy}")
    return ctx.make_result(cid, tier, feat, "PASS", f"All {clippy_cmds} cargo clippy command(s) enforce -D warnings without -A warnings")


def _targets_e2e_manifest(args_before_dd: str, norm_wd: str) -> bool:
    if norm_wd == "e2e_tests" or norm_wd.startswith("e2e_tests/"):
        return True
    if re.search(r"(?:^|\s)--manifest-path(?:=|\s+)(?:\./)?e2e_tests/Cargo\.toml(?:\s|$)", args_before_dd):
        return True
    return False


def _has_non_root_manifest(args_before_dd: str) -> bool:
    m = re.search(r"(?:^|\s)--manifest-path(?:=|\s+)(\S+)", args_before_dd)
    if not m:
        return False
    mpath = m.group(1).strip("'\"").removeprefix("./")
    return mpath != "Cargo.toml"


def check_t2_f8_05(ctx: CheckContext) -> CheckResult:
    cid, tier, feat = "T2-F8-05", 2, "F8"
    ci_path = ctx.repo_root / ".github" / "workflows" / "ci.yml"
    doc, err = load_yaml_file(ctx, ci_path, run_ruby_check=False)
    if err or not isinstance(doc, dict):
        return ctx.make_result(cid, tier, feat, "FAIL", err or f"Cannot parse {ci_path}")

    clippy_ws = 0
    test_ws = 0
    bad_cmds: list[str] = []

    for job in expand_ci_jobs(doc):
        defaults_tbl = job.get("defaults") if isinstance(job.get("defaults"), dict) else {}
        run_defaults = defaults_tbl.get("run") if isinstance(defaults_tbl.get("run"), dict) else {}
        for step in job.get("steps") or []:
            if not isinstance(step, dict) or not isinstance(step.get("run"), str):
                continue
            working_dir = str(step.get("working-directory") or run_defaults.get("working-directory") or "")
            norm_wd = working_dir.strip().strip("'\"").removeprefix("./").rstrip("/")
            for cmd in normalize_shell_commands(step["run"]):
                parsed = parse_shell_cargo_command(cmd)
                if parsed is None:
                    continue
                _, subcmd, args_str = parsed
                if subcmd not in ("clippy", "test"):
                    continue
                args_before_dd = re.split(r"(?:^|\s)--(?:\s|$)", args_str, maxsplit=1)[0]
                if _targets_e2e_manifest(args_before_dd, norm_wd):
                    continue
                has_ws = re.search(r"(?:^|\s)--workspace(?:\s|$)", args_before_dd) is not None
                has_exclude = re.search(r"(?:^|\s)--exclude(?:=|\s|$)", args_before_dd) is not None
                bad_wd = norm_wd not in ("", ".")
                bad_mp = _has_non_root_manifest(args_before_dd)
                if subcmd == "clippy":
                    if has_ws and not has_exclude and not bad_wd and not bad_mp:
                        clippy_ws += 1
                    else:
                        bad_cmds.append(cmd)
                elif subcmd == "test":
                    if has_ws and not has_exclude and not bad_wd and not bad_mp:
                        test_ws += 1
                    else:
                        bad_cmds.append(cmd)

    if bad_cmds or clippy_ws == 0 or test_ws == 0:
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"ci.yml workspace coverage invalid (clippy_ws={clippy_ws}, test_ws={test_ws}, non_workspace_cmds={bad_cmds})",
        )
    return ctx.make_result(cid, tier, feat, "PASS", "ci.yml runs cargo clippy --workspace and cargo test --workspace without partial filtering")


CHECKS: list[tuple[str, Callable[[CheckContext], CheckResult]]] = [
    ("T2-F1-01", check_t2_f1_01),
    ("T2-F1-02", check_t2_f1_02),
    ("T2-F1-03", check_t2_f1_03),
    ("T2-F1-04", check_t2_f1_04),
    ("T2-F1-05", check_t2_f1_05),
    ("T2-F3-01", check_t2_f3_01),
    ("T2-F3-02", check_t2_f3_02),
    ("T2-F3-04", check_t2_f3_04),
    ("T2-F6-01", check_t2_f6_01),
    ("T2-F6-02", check_t2_f6_02),
    ("T2-F6-03", check_t2_f6_03),
    ("T2-F6-04", check_t2_f6_04),
    ("T2-F6-05", check_t2_f6_05),
    ("T2-F7-01", check_t2_f7_01),
    ("T2-F7-02", check_t2_f7_02),
    ("T2-F7-04", check_t2_f7_04),
    ("T2-F7-05", check_t2_f7_05),
    ("T2-F8-01", check_t2_f8_01),
    ("T2-F8-02", check_t2_f8_02),
    ("T2-F8-03", check_t2_f8_03),
    ("T2-F8-04", check_t2_f8_04),
    ("T2-F8-05", check_t2_f8_05),
]


def run_all(ctx: CheckContext) -> list[CheckResult]:
    return [fn(ctx) for _, fn in CHECKS]
