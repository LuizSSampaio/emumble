"""Tier 1 Linux native toolchain checks in devenv.nix (T1-F6-01..T1-F6-05)."""

from __future__ import annotations

import re

from checks.common import (
    CheckContext,
    CheckResult,
    NixSyntaxError,
    extract_nix_list_items,
    parse_nix_file,
)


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
