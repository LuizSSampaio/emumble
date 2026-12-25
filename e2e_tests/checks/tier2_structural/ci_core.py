"""Tier 2 GitHub Actions CI structure, masking, and cross-build checks (T2-F8-01..03)."""

from __future__ import annotations

import re
from typing import Any

from checks.common import (
    CheckContext,
    CheckResult,
    collect_job_env,
    expand_ci_jobs,
    get_yaml_on_section,
    load_yaml_file,
    normalize_shell_commands,
    parse_shell_cargo_command,
    split_shell_clauses,
    strip_shell_comments,
)


_SET_PLUS_E_RE = re.compile(r"^set\s+(?:[^#;|&]*\s)?(?:\+[A-Za-z]*e|\+o\s+errexit)(?:\s|$)")
_CARGO_MASK_SUBCMDS = frozenset({"fmt", "clippy", "test", "check", "build"})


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
