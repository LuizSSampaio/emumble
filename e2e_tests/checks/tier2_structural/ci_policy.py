"""Tier 2 GitHub Actions CI lint-policy and workspace-coverage checks (T2-F8-04/05)."""

from __future__ import annotations

import re
from typing import Any

from checks.common import (
    CheckContext,
    CheckResult,
    collect_job_env,
    expand_ci_jobs,
    load_yaml_file,
    normalize_shell_commands,
    parse_shell_cargo_command,
)


_FORBIDDEN_LINT_FLAG_RE = re.compile(
    r"(?:^|[\s\"'=\x1f])(?:-A[\s\x1f]*warnings\b|--allow(?:=|\s|\x1f)warnings\b|--cap-lints(?:[\s\x1f]+|=)allow\b)"
)
_DENY_WARNINGS_RE = re.compile(
    r"(?:^|[\s\"'=\x1f])(?:-D[\s\x1f]*warnings\b|--deny(?:=|\s|\x1f)warnings\b)"
)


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
