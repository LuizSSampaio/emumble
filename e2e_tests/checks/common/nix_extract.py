"""Nix let-expansion, list-item extraction, and string reconstruction helpers."""

from __future__ import annotations

from .nix_lexer import NixToken
from .shell_scan import strip_shell_comments


def _is_nix_attr_path_tokens(toks: list[NixToken]) -> bool:
    if not toks or len(toks) % 2 == 0:
        return False
    for idx, tok in enumerate(toks):
        if idx % 2 == 0:
            if tok.kind != "IDENT":
                return False
        else:
            if not (tok.kind == "SYM" and tok.value == "."):
                return False
    return True


def expand_nix_expr_tokens(
    expr_tokens: list[NixToken],
    let_bindings: dict[str, list[NixToken]],
    seen_vars: set[str] | None = None,
) -> list[NixToken]:
    """Expand `let` variable references (including dotted attrset prefixes) inside a Nix expression."""
    visited = set(seen_vars) if seen_vars else set()
    expanded: list[NixToken] = []
    n = len(expr_tokens)
    i = 0
    while i < n:
        tok = expr_tokens[i]
        prev_is_dot = i > 0 and expr_tokens[i - 1].kind == "SYM" and expr_tokens[i - 1].value == "."
        next_is_dot = i + 1 < n and expr_tokens[i + 1].kind == "SYM" and expr_tokens[i + 1].value == "."
        if (
            tok.kind == "IDENT"
            and not prev_is_dot
            and tok.value in let_bindings
            and tok.value not in visited
        ):
            rhs = let_bindings[tok.value]
            if not next_is_dot or _is_nix_attr_path_tokens(rhs):
                expanded.extend(expand_nix_expr_tokens(rhs, let_bindings, visited | {tok.value}))
                i += 1
                continue
        expanded.append(tok)
        i += 1
    return expanded


def extract_nix_list_items(
    expr_tokens: list[NixToken],
    let_bindings: dict[str, list[NixToken]],
    include_strings: bool = True,
) -> list[str]:
    """Collect dotted attribute names (and optionally string values) from Nix list expressions."""
    expanded = expand_nix_expr_tokens(expr_tokens, let_bindings)
    items: list[str] = []
    n = len(expanded)
    i = 0
    while i < n:
        tok = expanded[i]
        if tok.kind == "STR":
            if include_strings:
                items.append(tok.value)
            i += 1
            continue
        if tok.kind == "IDENT":
            parts = [tok.value]
            j = i + 1
            while (
                j + 1 < n
                and expanded[j].kind == "SYM"
                and expanded[j].value == "."
                and expanded[j + 1].kind in ("IDENT", "STR")
            ):
                parts.append(expanded[j + 1].value)
                j += 2
            items.append(".".join(parts))
            i = j
            continue
        i += 1
    return items


def extract_nix_string_text(
    expr_tokens: list[NixToken],
    let_bindings: dict[str, list[NixToken]],
    strip_comments: bool = False,
) -> str:
    """Reconstruct readable text from string literals and antiquotations in a Nix binding."""
    expanded = expand_nix_expr_tokens(expr_tokens, let_bindings)
    if not strip_comments:
        parts: list[str] = []
        for tok in expanded:
            if tok.kind in ("STR", "IDENT", "PATH", "NUM"):
                parts.append(tok.value)
            elif tok.kind == "SYM" and tok.value in (".", "/", "-"):
                parts.append(tok.value)
            else:
                parts.append(" ")
        return " ".join(parts)

    buf: list[str] = []
    interp_depth = 0
    prev_was_word = False
    for tok in expanded:
        if tok.kind == "SYM" and tok.value == "${":
            interp_depth += 1
            prev_was_word = False
            continue
        if tok.kind == "SYM" and tok.value == "}" and interp_depth > 0:
            interp_depth -= 1
            prev_was_word = False
            continue
        if tok.kind == "STR":
            if buf and not buf[-1].endswith((" ", "\n", "\t", '"', "'", "/", ".", "-", "=")):
                buf.append(" ")
            buf.append(tok.value)
            prev_was_word = False
        elif tok.kind in ("IDENT", "PATH", "NUM"):
            if prev_was_word:
                buf.append(" ")
            buf.append(tok.value)
            prev_was_word = True
        elif tok.kind == "SYM" and tok.value in (".", "/", "-"):
            buf.append(tok.value)
            prev_was_word = False
        elif tok.kind == "SYM" and tok.value == "+":
            buf.append(" ")
            prev_was_word = False
        else:
            if buf and not buf[-1].endswith((" ", "\n", "\t")):
                buf.append(" ")
            prev_was_word = False
    return strip_shell_comments("".join(buf))
