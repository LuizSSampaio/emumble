"""Shell comment stripping, clause splitting, and Cargo command parsing helpers."""

from __future__ import annotations

import re


def strip_shell_comments(text: str) -> str:
    """Strip shell `#` comments outside single/double quotes while preserving newlines."""
    lines = text.split("\n")
    out_lines: list[str] = []
    in_sq = False
    in_dq = False
    for line in lines:
        i = 0
        n = len(line)
        cut = n
        while i < n:
            ch = line[i]
            if ch == "\\" and not in_sq:
                i += 2
                continue
            if ch == "'" and not in_dq:
                in_sq = not in_sq
            elif ch == '"' and not in_sq:
                in_dq = not in_dq
            elif ch == "#" and not in_sq and not in_dq:
                if i == 0 or line[i - 1].isspace() or line[i - 1] in ";|&(":
                    cut = i
                    break
            i += 1
        out_lines.append(line[:cut])
    return "\n".join(out_lines)


def split_shell_clauses(run_script: str) -> list[tuple[str, str]]:
    """Join continuations, strip `#` comments, and split into (clause, trailing_op) tuples."""
    joined = re.sub(r"\\\r?\n", " ", run_script)
    cleaned = strip_shell_comments(joined)
    clauses: list[tuple[str, str]] = []
    for raw_line in cleaned.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        in_sq = False
        in_dq = False
        start = 0
        i = 0
        n = len(line)
        while i < n:
            ch = line[i]
            if ch == "\\" and not in_sq:
                i += 2
                continue
            if ch == "'" and not in_dq:
                in_sq = not in_sq
            elif ch == '"' and not in_sq:
                in_dq = not in_dq
            elif not in_sq and not in_dq:
                if line[i : i + 2] in ("&&", "||"):
                    op = line[i : i + 2]
                    piece = line[start:i].strip()
                    if piece:
                        clauses.append((piece, op))
                    i += 2
                    start = i
                    continue
                if ch == ";":
                    piece = line[start:i].strip()
                    if piece:
                        clauses.append((piece, ";"))
                    i += 1
                    start = i
                    continue
            i += 1
        tail = line[start:].strip()
        if tail:
            clauses.append((tail, ""))
    return clauses


def normalize_shell_commands(run_script: str) -> list[str]:
    """Normalize line continuations, strip comments, and split a `run:` script into clauses."""
    return [clause for clause, _ in split_shell_clauses(run_script)]


def _split_shell_pipeline(clause: str) -> list[str]:
    stages: list[str] = []
    in_sq = False
    in_dq = False
    start = 0
    i = 0
    n = len(clause)
    while i < n:
        ch = clause[i]
        if ch == "\\" and not in_sq:
            i += 2
            continue
        if ch == "'" and not in_dq:
            in_sq = not in_sq
        elif ch == '"' and not in_sq:
            in_dq = not in_dq
        elif ch == "|" and not in_sq and not in_dq:
            if clause[i : i + 2] == "||":
                i += 2
                continue
            stage = clause[start:i].strip()
            if stage:
                stages.append(stage)
            i += 1
            start = i
            continue
        i += 1
    tail = clause[start:].strip()
    if tail:
        stages.append(tail)
    return stages


def _tokenize_shell_words(stage: str) -> list[tuple[str, str]]:
    """Return list of (raw_word, unquoted_word) preserving ${{ ... }} blocks."""
    words: list[tuple[str, str]] = []
    i = 0
    n = len(stage)
    while i < n:
        while i < n and stage[i].isspace():
            i += 1
        if i >= n:
            break
        raw_buf: list[str] = []
        uq_buf: list[str] = []
        in_sq = False
        in_dq = False
        while i < n:
            ch = stage[i]
            if not in_sq and not in_dq and ch.isspace():
                break
            if not in_sq and stage.startswith("${{", i):
                end_expr = stage.find("}}", i + 3)
                if end_expr != -1:
                    chunk = stage[i : end_expr + 2]
                    raw_buf.append(chunk)
                    uq_buf.append(chunk)
                    i = end_expr + 2
                    continue
            if ch == "\\" and not in_sq and i + 1 < n:
                raw_buf.append(stage[i : i + 2])
                uq_buf.append(stage[i + 1])
                i += 2
                continue
            if ch == "'" and not in_dq:
                in_sq = not in_sq
                raw_buf.append(ch)
                i += 1
                continue
            if ch == '"' and not in_sq:
                in_dq = not in_dq
                raw_buf.append(ch)
                i += 1
                continue
            raw_buf.append(ch)
            uq_buf.append(ch)
            i += 1
        words.append(("".join(raw_buf), "".join(uq_buf)))
    return words


def parse_shell_cargo_command(clause: str) -> tuple[dict[str, str], str, str] | None:
    """Parse a shell clause for a command-position `cargo <subcmd> ...` invocation.

    Returns (inline_env, subcmd, args_str) or None if not a cargo command (e.g. `echo "cargo ..."`).
    """
    prefixes = {"then", "do", "else", "elif", "!", "exec", "command", "time", "env"}
    for stage in _split_shell_pipeline(clause):
        cleaned_stage = stage.lstrip()
        while cleaned_stage.startswith("("):
            cleaned_stage = cleaned_stage[1:].lstrip()
        words = _tokenize_shell_words(cleaned_stage)
        inline_env: dict[str, str] = {}
        idx = 0
        while idx < len(words):
            raw_w, uq_w = words[idx]
            if uq_w in prefixes and raw_w == uq_w:
                idx += 1
                continue
            eq_pos = raw_w.find("=")
            if eq_pos > 0:
                key = raw_w[:eq_pos]
                if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", key):
                    inline_env[key] = uq_w[eq_pos + 1 :]
                    idx += 1
                    continue
            break
        if idx >= len(words):
            continue
        _, cmd_name = words[idx]
        if cmd_name.rsplit("/", 1)[-1] != "cargo":
            continue
        idx += 1
        while idx < len(words) and words[idx][1].startswith("+"):
            idx += 1
        if idx >= len(words):
            continue
        subcmd = words[idx][1]
        if not re.fullmatch(r"[a-z][a-z0-9_-]*", subcmd):
            continue
        args_str = " ".join(uq for _, uq in words[idx + 1 :])
        return (inline_env, subcmd, args_str)
    return None
