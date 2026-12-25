"""Tier 2 environment-mutation safety check (T2-F1-03) and Rust use-tree scanner."""

from __future__ import annotations

import re
from pathlib import Path

from checks.common import CheckContext, CheckResult, strip_rust_comments_and_strings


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
