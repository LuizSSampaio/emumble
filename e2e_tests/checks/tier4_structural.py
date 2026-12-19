"""Tier 4 full workspace, toolchain, CI, and headless binary smoke gate (T4-10)."""

from __future__ import annotations

import json
import os
import tempfile
from pathlib import Path
from typing import Callable

from .common import (
    CheckContext,
    CheckResult,
    build_metadata_maps,
    make_headless_env,
)
from . import tier1_structural, tier2_structural, tier3_structural


def _run_with_timeout(
    ctx: CheckContext,
    timeout_bin: str | None,
    sec: int,
    cmd: list[str],
    env: dict[str, str],
):
    wrapped = [timeout_bin, "-k", "2s", f"{sec}s"] + cmd if timeout_bin else cmd
    return ctx.run(wrapped, extra_env=env, timeout=float(sec + 10))


def check_t4_10(ctx: CheckContext) -> CheckResult:
    """End-to-end workspace, toolchain, CI, and headless emumble binary smoke gate."""
    cid, tier, feat = "T4-10", 4, "F1,F3,F6,F7,F8"
    passed_parts: list[str] = []
    failed_parts: list[str] = []
    info_notes: list[str] = []

    # 1. Constituent structural, toolchain, and CI invariants (no short-circuiting)
    structural_checks = [
        tier1_structural.check_t1_f1_01,
        tier1_structural.check_t1_f1_02,
        tier1_structural.check_t1_f1_03,
        tier1_structural.check_t1_f1_04,
        tier2_structural.check_t2_f1_01,
        tier2_structural.check_t2_f1_02,
        tier2_structural.check_t2_f1_03,
        tier2_structural.check_t2_f1_05,
        tier3_structural.check_t3_01,
        tier3_structural.check_t3_08,
        tier3_structural.check_t3_09,
        tier2_structural.check_t2_f8_01,
        tier2_structural.check_t2_f8_02,
        tier2_structural.check_t2_f8_03,
        tier2_structural.check_t2_f8_04,
        tier2_structural.check_t2_f8_05,
    ]
    for fn in structural_checks:
        res = fn(ctx)
        if res.status == "PASS":
            passed_parts.append(res.check_id)
        else:
            detail_line = f"{res.check_id}: [{res.status}] {res.summary}"
            if res.details:
                detail_line += f" | {res.details.splitlines()[0]}"
            failed_parts.append(detail_line)

    # 2. Local CI suite (fmt, clippy, test, check Linux target)
    local_ci = tier1_structural.check_t1_f8_05(ctx)
    if local_ci.status == "PASS":
        passed_parts.append("local-ci(fmt/clippy/test/check)")
    else:
        failed_parts.append(f"local-ci: {local_ci.summary}")

    # 3. Build emumble binary & run headless smoke checks
    meta, meta_err = ctx.get_metadata(no_deps=True)
    if meta_err or meta is None:
        failed_parts.append(f"emumble-build: {meta_err or 'cargo metadata --no-deps failed'}")
    else:
        _, ws_name_to_pkg, _ = build_metadata_maps(meta)
        if "emumble-app" not in ws_name_to_pkg:
            failed_parts.append("emumble-build: workspace missing emumble-app crate")
        else:
            manifest = ctx.repo_root / "Cargo.toml"
            bld = ctx.run(
                ["cargo", "build", "--manifest-path", str(manifest), "-p", "emumble-app", "--bin", "emumble"],
                timeout=300.0,
            )
            if bld.returncode != 0:
                failed_parts.append(f"emumble-build: cargo build -p emumble-app --bin emumble failed (rc={bld.returncode})")
            else:
                passed_parts.append("emumble-build")
                target_dir = Path(meta.get("target_directory") or (ctx.repo_root / "target"))
                bin_path = target_dir / "debug" / ("emumble.exe" if os.name == "nt" else "emumble")
                if not bin_path.is_file() or not os.access(bin_path, os.X_OK):
                    failed_parts.append(f"emumble-smoke: compiled binary missing or non-executable at {bin_path}")
                else:
                    timeout_bin = ctx.which("timeout")
                    with tempfile.TemporaryDirectory() as tmp:
                        tmp_path = Path(tmp)
                        headless_env = make_headless_env(tmp_path, ctx.build_env())

                        # (a) --help (note rune prints help to stderr!)
                        help_res = _run_with_timeout(ctx, timeout_bin, 10, [str(bin_path), "--help"], headless_env)
                        if help_res.timed_out or help_res.returncode != 0 or not help_res.combined:
                            failed_parts.append(
                                f"emumble-help: rc={help_res.returncode} timed_out={help_res.timed_out} out={help_res.combined[:200]!r}"
                            )
                        else:
                            passed_parts.append("emumble-help")

                        # (b) --tree <p> --settle
                        tree_file = tmp_path / "tree.json"
                        tree_res = _run_with_timeout(
                            ctx,
                            timeout_bin,
                            20,
                            [str(bin_path), "--tree", str(tree_file), "--settle"],
                            headless_env,
                        )
                        if tree_res.timed_out or tree_res.returncode != 0 or not tree_file.is_file():
                            failed_parts.append(
                                f"emumble-tree: rc={tree_res.returncode} timed_out={tree_res.timed_out} file_exists={tree_file.is_file()} err={tree_res.combined[:200]!r}"
                            )
                        else:
                            try:
                                parsed_tree = json.loads(tree_file.read_text(encoding="utf-8"))
                                if not isinstance(parsed_tree, dict):
                                    failed_parts.append("emumble-tree: tree.json did not parse as JSON object")
                                else:
                                    passed_parts.append("emumble-tree")
                            except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
                                failed_parts.append(f"emumble-tree: invalid tree.json ({exc})")

                        # (c) --snap <p> --settle
                        snap_file = tmp_path / "snap.png"
                        snap_res = _run_with_timeout(
                            ctx,
                            timeout_bin,
                            20,
                            [str(bin_path), "--snap", str(snap_file), "--settle"],
                            headless_env,
                        )
                        if snap_res.timed_out or snap_res.returncode != 0 or not snap_file.is_file():
                            failed_parts.append(
                                f"emumble-snap: rc={snap_res.returncode} timed_out={snap_res.timed_out} file_exists={snap_file.is_file()} err={snap_res.combined[:200]!r}"
                            )
                        else:
                            try:
                                sig = snap_file.read_bytes()[:8]
                                if sig != b"\x89PNG\r\n\x1a\n":
                                    failed_parts.append(f"emumble-snap: output missing PNG header (got {sig!r})")
                                else:
                                    passed_parts.append("emumble-snap")
                            except OSError as exc:
                                failed_parts.append(f"emumble-snap: cannot read snap.png ({exc})")

                        # (d) bare emumble without display exits non-zero fast (no hang)
                        nodisp_res = _run_with_timeout(ctx, timeout_bin, 10, [str(bin_path)], headless_env)
                        if (
                            nodisp_res.timed_out
                            or nodisp_res.returncode <= 0
                            or nodisp_res.returncode in (124, 126, 127)
                            or nodisp_res.returncode >= 128
                        ):
                            failed_parts.append(
                                f"emumble-no-display: expected fast non-zero exit without timeout/signal/exec failure, got rc={nodisp_res.returncode} timed_out={nodisp_res.timed_out}"
                            )
                        else:
                            passed_parts.append("emumble-no-display")

    # 4. Opportunistic Windows cross-check when MinGW toolchain is available on host
    rustup = ctx.which("rustup")
    mingw_gcc = ctx.which("x86_64-w64-mingw32-gcc")
    mingw_ar = ctx.which("x86_64-w64-mingw32-ar")
    nasm = ctx.which("nasm")
    env_map = ctx.build_env()
    has_prebuilt_nasm = str(env_map.get("AWS_LC_SYS_PREBUILT_NASM", "")).strip().lower() in ("1", "true", "yes")
    has_win_target = False
    if rustup:
        rt = ctx.run([rustup, "target", "list", "--installed"], timeout=30.0)
        if rt.returncode == 0 and "x86_64-pc-windows-gnu" in rt.stdout.splitlines():
            has_win_target = True

    if has_win_target and mingw_gcc and mingw_ar and (nasm or has_prebuilt_nasm):
        win_chk = ctx.run(
            ["cargo", "check", "--manifest-path", str(ctx.repo_root / "Cargo.toml"), "--workspace", "--target", "x86_64-pc-windows-gnu"],
            timeout=300.0,
        )
        if win_chk.returncode == 0:
            passed_parts.append("mingw-cross-check")
        else:
            failed_parts.append(f"mingw-cross-check: failed (rc={win_chk.returncode})")
    else:
        info_notes.append("mingw-cross-check: deferred to ENV-MINGW (host lacks x86_64-pc-windows-gnu/mingw-gcc/nasm)")

    details_lines = [
        f"Passed sub-checks ({len(passed_parts)}): {', '.join(passed_parts)}",
    ]
    if info_notes:
        details_lines.append("Notes: " + "; ".join(info_notes))
    if failed_parts:
        details_lines.append(f"Failed sub-checks ({len(failed_parts)}):")
        details_lines.extend(f"  - {item}" for item in failed_parts)
        return ctx.make_result(
            cid,
            tier,
            feat,
            "FAIL",
            f"T4-10 gate failed {len(failed_parts)} sub-check(s) ({len(passed_parts)} passed)",
            "\n".join(details_lines),
        )

    return ctx.make_result(
        cid,
        tier,
        feat,
        "PASS",
        f"T4-10 full workspace, toolchain, CI, and headless emumble smoke gate passed ({len(passed_parts)} sub-checks)",
        "\n".join(details_lines),
    )


CHECKS: list[tuple[str, Callable[[CheckContext], CheckResult]]] = [
    ("T4-10", check_t4_10),
]


def run_all(ctx: CheckContext) -> list[CheckResult]:
    return [fn(ctx) for _, fn in CHECKS]
