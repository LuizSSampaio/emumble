"""Rust cfg(test), unsafe/extern, and module-path scanners."""

from __future__ import annotations

import re
from pathlib import Path

from .rust_cfg import (
    _find_matching_delim,
    _inline_mod_name_before_brace,
    _is_cfg_target_os,
    _is_positive_cfg_test,
    _qualify_mod_name,
    _scan_rust_item_end,
)


def strip_rust_cfg_test_blocks(stripped_code: str) -> tuple[str, set[str], bool]:
    """Strip #[cfg(test)] items from comment/string-stripped Rust code.

    Returns (cleaned_code, gated_test_mod_names, whole_file_is_cfg_test).
    """
    n = len(stripped_code)
    chars = list(stripped_code)
    gated_mods: set[str] = set()
    whole_file_test = False
    block_stack: list[str | None] = []
    i = 0
    while i < n:
        ch = stripped_code[i]
        if ch == "{":
            block_stack.append(_inline_mod_name_before_brace(stripped_code, i))
            i += 1
            continue
        if ch == "}":
            if block_stack:
                block_stack.pop()
            i += 1
            continue

        if ch == "#":
            m_inner = re.match(r"#\s*!\s*\[", stripped_code[i:])
            if m_inner:
                open_b = i + m_inner.end() - 1
                end_b = _find_matching_delim(stripped_code, open_b, "[", "]")
                body = stripped_code[open_b + 1 : end_b - 1]
                if _is_positive_cfg_test(body) and not block_stack:
                    whole_file_test = True
                i = end_b
                continue

            m_outer = re.match(r"#\s*\[", stripped_code[i:])
            if m_outer:
                attr_group_start = i
                has_cfg_test = False
                after_attrs = i
                while after_attrs < n:
                    ws_m = re.match(r"\s*#\s*\[", stripped_code[after_attrs:])
                    if not ws_m:
                        break
                    nb = after_attrs + ws_m.end() - 1
                    end_b = _find_matching_delim(stripped_code, nb, "[", "]")
                    body = stripped_code[nb + 1 : end_b - 1]
                    if _is_positive_cfg_test(body):
                        has_cfg_test = True
                    after_attrs = end_b
                if has_cfg_test:
                    mod_decl = re.match(
                        r"\s*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;",
                        stripped_code[after_attrs:],
                    )
                    if mod_decl:
                        gated_mods.add(_qualify_mod_name(block_stack, mod_decl.group(1)))
                    item_end = _scan_rust_item_end(stripped_code, after_attrs)
                    for idx in range(attr_group_start, item_end):
                        if chars[idx] != "\n":
                            chars[idx] = " "
                    i = item_end
                    continue
                i = after_attrs
                continue
        i += 1
    return "".join(chars), gated_mods, whole_file_test


def find_ungated_unsafe_and_extern(
    stripped_code: str,
    file_already_gated: bool = False,
) -> tuple[list[tuple[int, str]], set[str]]:
    """Inspect comment/string/cfg(test)-stripped Rust code for ungated unsafe or extern ABI.

    Returns (list of (line_no, snippet), set of `#[cfg(... target_os ...)] mod <name>;` names).
    """
    n = len(stripped_code)
    gated_spans: list[tuple[int, int]] = []
    gated_submods: set[str] = set()
    block_stack: list[tuple[int, str | None]] = []
    whole_file_gated = file_already_gated

    i = 0
    while i < n:
        ch = stripped_code[i]
        if ch == "{":
            block_stack.append((i, _inline_mod_name_before_brace(stripped_code, i)))
            i += 1
            continue
        if ch == "}":
            if block_stack:
                block_stack.pop()
            i += 1
            continue
        if ch == "#":
            m_inner = re.match(r"#\s*!\s*\[", stripped_code[i:])
            if m_inner:
                open_b = i + m_inner.end() - 1
                end_b = _find_matching_delim(stripped_code, open_b, "[", "]")
                body = stripped_code[open_b + 1 : end_b - 1]
                if _is_cfg_target_os(body):
                    if not block_stack:
                        whole_file_gated = True
                    else:
                        block_open = block_stack[-1][0]
                        block_end = _find_matching_delim(stripped_code, block_open, "{", "}")
                        gated_spans.append((block_open, block_end))
                i = end_b
                continue

            m_outer = re.match(r"#\s*\[", stripped_code[i:])
            if m_outer:
                open_b = i + m_outer.end() - 1
                end_b = _find_matching_delim(stripped_code, open_b, "[", "]")
                body = stripped_code[open_b + 1 : end_b - 1]
                if _is_cfg_target_os(body):
                    after_attrs = end_b
                    while after_attrs < n:
                        ws_m = re.match(r"\s*#\s*\[", stripped_code[after_attrs:])
                        if ws_m:
                            nb = after_attrs + ws_m.end() - 1
                            after_attrs = _find_matching_delim(stripped_code, nb, "[", "]")
                        else:
                            break
                    mod_decl = re.match(
                        r"\s*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;",
                        stripped_code[after_attrs:],
                    )
                    if mod_decl:
                        mod_stack = [m for _, m in block_stack]
                        gated_submods.add(_qualify_mod_name(mod_stack, mod_decl.group(1)))
                    item_end = _scan_rust_item_end(stripped_code, after_attrs)
                    gated_spans.append((i, item_end))
                    i = end_b
                    continue
                i = end_b
                continue
        i += 1

    if whole_file_gated:
        return [], gated_submods

    def _in_gated(pos: int) -> bool:
        return any(start <= pos < end for start, end in gated_spans)

    findings: list[tuple[int, str]] = []
    seen_positions: set[int] = set()
    for pattern in (r"\bunsafe\b", r'\bextern\s*""'):
        for m in re.finditer(pattern, stripped_code):
            pos = m.start()
            if pos in seen_positions:
                continue
            if not _in_gated(pos):
                seen_positions.add(pos)
                line_no = stripped_code.count("\n", 0, pos) + 1
                line_start = stripped_code.rfind("\n", 0, pos) + 1
                line_end = stripped_code.find("\n", pos)
                if line_end == -1:
                    line_end = n
                snippet = stripped_code[line_start:line_end].strip()
                findings.append((line_no, snippet))
    findings.sort(key=lambda item: item[0])
    return findings, gated_submods


def collect_crate_src_files(src_dir: Path) -> list[Path]:
    return sorted(src_dir.rglob("*.rs"))


def module_prefix_for_file(rel_parts: tuple[str, ...]) -> str:
    """Return the Rust module path prefix declared by a source file inside src/."""
    if not rel_parts:
        return ""
    parts = list(rel_parts)
    if parts[-1] in ("lib.rs", "main.rs", "mod.rs"):
        parts.pop()
    elif parts[-1].endswith(".rs"):
        parts[-1] = parts[-1][:-3]
    return "/".join(parts)


def is_module_gated_by_parent(rel_parts: tuple[str, ...], gated_mods: set[str]) -> bool:
    """Check whether a relative path inside src/ falls under a path-qualified gated mod."""
    if not rel_parts or not gated_mods:
        return False
    if len(rel_parts) == 1 and rel_parts[0] in ("lib.rs", "main.rs"):
        return False
    parts = list(rel_parts)
    if parts[-1].endswith(".rs"):
        parts[-1] = parts[-1][:-3]
    if parts[-1] == "mod":
        parts.pop()
    if not parts:
        return False
    mod_path = "/".join(parts)
    return any(mod_path == gm or mod_path.startswith(f"{gm}/") for gm in gated_mods)
