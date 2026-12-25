"""Tier 2 Linux Nix/devenv boundary and lock consistency checks (T2-F6-01..T2-F6-05)."""

from __future__ import annotations

import json
import re

from checks.common import (
    CheckContext,
    CheckResult,
    NixSyntaxError,
    extract_nix_list_items,
    extract_nix_string_text,
    load_yaml_file,
    parse_nix_file,
)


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
