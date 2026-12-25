"""Tier 1 GitHub Actions CI checks (T1-F8-01..T1-F8-05)."""

from __future__ import annotations

import re

from checks.common import (
    CheckContext,
    CheckResult,
    collect_job_env,
    expand_ci_jobs,
    get_yaml_on_section,
    load_yaml_file,
    normalize_shell_commands,
    parse_shell_cargo_command,
)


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
