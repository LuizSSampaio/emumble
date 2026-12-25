"""Rust #[cfg(...)] predicate parsing and item-boundary helpers."""

from __future__ import annotations

import itertools
import re
from typing import Any, Mapping

from .rust_lexer import _KNOWN_TARGET_OS


_CFG_TOKEN_RE = re.compile(r'\s*(?:([A-Za-z_][A-Za-z0-9_]*)|"([^"]*)"|([(),=]))')


def _find_matching_delim(code: str, open_idx: int, open_ch: str, close_ch: str) -> int:
    depth = 0
    i = open_idx
    n = len(code)
    while i < n:
        if code[i] == open_ch:
            depth += 1
        elif code[i] == close_ch:
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    return n


def _parse_cfg_predicate(attr_body: str) -> Any | None:
    m = re.match(r"^\s*cfg\s*\((.*)\)\s*$", attr_body, re.DOTALL)
    if not m:
        return None
    src = m.group(1)
    tokens: list[tuple[str, str]] = []
    pos = 0
    while pos < len(src):
        if src[pos:].strip() == "":
            break
        tm = _CFG_TOKEN_RE.match(src, pos)
        if not tm:
            return None
        if tm.group(1) is not None:
            tokens.append(("IDENT", tm.group(1)))
        elif tm.group(2) is not None:
            tokens.append(("STR", tm.group(2)))
        else:
            tokens.append(("SYM", tm.group(3)))
        pos = tm.end()
    if not tokens:
        return None
    idx = 0

    def _parse_expr() -> Any | None:
        nonlocal idx
        if idx >= len(tokens) or tokens[idx][0] != "IDENT":
            return None
        name = tokens[idx][1]
        idx += 1
        if idx < len(tokens) and tokens[idx] == ("SYM", "("):
            idx += 1
            args: list[Any] = []
            while idx < len(tokens) and tokens[idx] != ("SYM", ")"):
                arg = _parse_expr()
                if arg is None:
                    return None
                args.append(arg)
                if idx < len(tokens) and tokens[idx] == ("SYM", ","):
                    idx += 1
                elif idx < len(tokens) and tokens[idx] != ("SYM", ")"):
                    return None
            if idx >= len(tokens) or tokens[idx] != ("SYM", ")"):
                return None
            idx += 1
            if name == "not":
                if len(args) != 1:
                    return None
                return ("not", args)
            if name in ("all", "any"):
                return (name, args)
            return None
        if idx < len(tokens) and tokens[idx] == ("SYM", "="):
            idx += 1
            if idx >= len(tokens) or tokens[idx][0] not in ("STR", "IDENT"):
                return None
            val = tokens[idx][1]
            idx += 1
            return ("kv", name, val)
        return ("flag", name)

    node = _parse_expr()
    if node is None or idx != len(tokens):
        return None
    return node


def _uniquify_empty_kvs(node: Any, counter: list[int]) -> Any:
    kind = node[0]
    if kind in ("all", "any"):
        return (kind, [_uniquify_empty_kvs(c, counter) for c in node[1]])
    if kind == "not":
        return ("not", [_uniquify_empty_kvs(node[1][0], counter)])
    if kind == "kv" and node[2] == "":
        cid = counter[0]
        counter[0] += 1
        return ("kv", f"{node[1]}#{cid}", "")
    return node


def _collect_cfg_atoms(node: Any, out: set[Any] | None = None) -> set[Any]:
    atoms = out if out is not None else set()
    kind = node[0]
    if kind in ("all", "any"):
        for c in node[1]:
            _collect_cfg_atoms(c, atoms)
    elif kind == "not":
        _collect_cfg_atoms(node[1][0], atoms)
    else:
        atoms.add(node)
    return atoms


def _eval_cfg(node: Any, env: Mapping[Any, bool]) -> bool:
    kind = node[0]
    if kind == "all":
        return all(_eval_cfg(c, env) for c in node[1])
    if kind == "any":
        return any(_eval_cfg(c, env) for c in node[1])
    if kind == "not":
        return not _eval_cfg(node[1][0], env)
    return bool(env.get(node, False))


def _is_positive_cfg_test(attr_body: str) -> bool:
    node = _parse_cfg_predicate(attr_body)
    if node is None:
        return False
    # Give stripped empty-string kv values distinct identities so two distinct
    # feature = "..." checks cannot collide as a fake contradiction.
    node = _uniquify_empty_kvs(node, [0])
    atoms = _collect_cfg_atoms(node)
    test_atom = ("flag", "test")
    if test_atom not in atoms:
        return False
    other_atoms = sorted(atoms - {test_atom})
    if len(other_atoms) > 8:
        return False
    for vals in itertools.product((False, True), repeat=len(other_atoms)):
        env: dict[Any, bool] = dict(zip(other_atoms, vals))
        env[test_atom] = False
        if _eval_cfg(node, env):
            return False
    return True


def _is_cfg_target_os(attr_body: str) -> bool:
    node = _parse_cfg_predicate(attr_body)
    if node is None:
        return False
    atoms = _collect_cfg_atoms(node)
    has_known_os = any(
        a[0] == "kv" and a[1] == "target_os" and a[2] in _KNOWN_TARGET_OS
        for a in atoms
    )
    if not has_known_os:
        return False
    other_atoms = sorted(a for a in atoms if not (a[0] == "kv" and a[1] == "target_os"))
    if len(other_atoms) > 8:
        return False
    for os_val in _KNOWN_TARGET_OS:
        always_false = True
        for vals in itertools.product((False, True), repeat=len(other_atoms)):
            env: dict[Any, bool] = dict(zip(other_atoms, vals))
            for a in atoms:
                if a[0] == "kv" and a[1] == "target_os":
                    env[a] = (a[2] == os_val)
            if _eval_cfg(node, env):
                always_false = False
                break
        if always_false:
            return True
    return False


def _scan_rust_item_end(code: str, start_idx: int) -> int:
    """Starting after one or more attributes, scan forward to the end of the Rust item."""
    n = len(code)
    j = start_idx
    while j < n:
        while j < n and code[j].isspace():
            j += 1
        if j < n and code[j] == "#" and j + 1 < n and code[j + 1] == "[":
            j = _find_matching_delim(code, j + 1, "[", "]")
            continue
        break

    paren_depth = 0
    bracket_depth = 0
    while j < n:
        ch = code[j]
        if ch == "(":
            paren_depth += 1
        elif ch == ")" and paren_depth > 0:
            paren_depth -= 1
        elif ch == "[":
            bracket_depth += 1
        elif ch == "]" and bracket_depth > 0:
            bracket_depth -= 1
        elif ch == ";" and paren_depth == 0 and bracket_depth == 0:
            return j + 1
        elif ch == "{" and paren_depth == 0 and bracket_depth == 0:
            end_brace = _find_matching_delim(code, j, "{", "}")
            k = end_brace
            while k < n and code[k].isspace():
                k += 1
            if k < n and code[k] == ";":
                return k + 1
            if re.match(r"else\b", code[k:]):
                j = k + 4
                continue
            return end_brace
        j += 1
    return n


def _inline_mod_name_before_brace(code: str, brace_idx: int) -> str | None:
    head = code[max(0, brace_idx - 128) : brace_idx]
    m = re.search(r"\bmod\s+([A-Za-z_][A-Za-z0-9_]*)\s*$", head)
    return m.group(1) if m else None


def _qualify_mod_name(block_stack: list[str | None], mod_name: str) -> str:
    prefix_parts = [m for m in block_stack if m is not None]
    if prefix_parts:
        return "/".join(prefix_parts + [mod_name])
    return mod_name
