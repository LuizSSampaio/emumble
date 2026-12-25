"""Nix attribute-set binding and duplicate-key scanning helpers."""

from __future__ import annotations

from .nix_extract import expand_nix_expr_tokens
from .nix_lexer import NixSyntaxError, NixToken


def _match_bracket(tokens: list[NixToken], idx: int, open_sym: str, close_sym: str) -> int:
    depth = 0
    i = idx
    n = len(tokens)
    while i < n:
        tok = tokens[i]
        if tok.kind == "SYM" and tok.value == open_sym:
            depth += 1
        elif tok.kind == "SYM" and tok.value == close_sym:
            depth -= 1
            if depth == 0:
                return i + 1
        elif tok.kind == "SYM" and tok.value == "${":
            depth += 1
        elif tok.kind == "SYM" and tok.value == "}" and open_sym == "${":
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    return n


def _unwrap_rhs_attrset(
    expr_tokens: list[NixToken],
    duplicate_keys: list[str],
) -> tuple[int, int, dict[str, list[NixToken]]] | None:
    """If expr_tokens is an attrset (optionally wrapped in rec / let..in / with..;), return (open_idx, end_idx, local_lets)."""
    k = 0
    n_expr = len(expr_tokens)
    local_lets: dict[str, list[NixToken]] = {}
    while k < n_expr:
        tk = expr_tokens[k]
        if tk.kind == "IDENT" and tk.value == "rec":
            k += 1
            continue
        if tk.kind == "IDENT" and tk.value == "let":
            local_flat: dict[tuple[str, ...], list[NixToken]] = {}
            next_k = _parse_attr_bindings(
                expr_tokens, k + 1, n_expr, (), local_flat, duplicate_keys, stop_on_in=True
            )
            if next_k <= k + 1 or expr_tokens[next_k - 1].value != "in":
                raise NixSyntaxError(f"Missing 'in' for 'let' expression at line {tk.line}")
            for lp, lv in local_flat.items():
                if len(lp) == 1:
                    local_lets[lp[0]] = lv
            k = next_k
            continue
        if tk.kind == "IDENT" and tk.value == "with":
            d = 0
            m = k + 1
            found_semi = False
            while m < n_expr:
                mt = expr_tokens[m]
                if mt.kind == "SYM" and mt.value in ("{", "[", "(", "${"):
                    d += 1
                elif mt.kind == "SYM" and mt.value in ("}", "]", ")"):
                    d -= 1
                elif mt.kind == "SYM" and mt.value == ";" and d == 0:
                    found_semi = True
                    m += 1
                    break
                m += 1
            if not found_semi:
                return None
            k = m
            continue
        break
    if k < n_expr and expr_tokens[k].kind == "SYM" and expr_tokens[k].value == "{":
        end_b = _match_bracket(expr_tokens, k, "{", "}")
        if end_b == n_expr or (
            end_b < n_expr
            and expr_tokens[end_b].kind == "SYM"
            and expr_tokens[end_b].value == "//"
        ):
            return (k, end_b, local_lets)
    return None


def _parse_attr_bindings(
    tokens: list[NixToken],
    start: int,
    end: int,
    prefix: tuple[str, ...],
    out_map: dict[tuple[str, ...], list[NixToken]],
    duplicate_keys: list[str],
    stop_on_in: bool = False,
    seen_paths: set[tuple[str, ...]] | None = None,
) -> int:
    """Parse `a.b = expr;` bindings inside `{ ... }` or `let ... in` and detect duplicates."""
    shared_seen = seen_paths if seen_paths is not None else set()
    i = start
    while i < end:
        tok = tokens[i]
        if stop_on_in and tok.kind == "IDENT" and tok.value == "in":
            return i + 1
        if tok.kind == "IDENT" and tok.value == "inherit":
            # Scan inherit [(src)] attr1 attr2 ... ;
            j = i + 1
            while j < end and not (tokens[j].kind == "SYM" and tokens[j].value == ";"):
                if tokens[j].kind == "SYM" and tokens[j].value == "(":
                    j = _match_bracket(tokens, j, "(", ")")
                    continue
                if tokens[j].kind in ("IDENT", "STR"):
                    path = prefix + (tokens[j].value,)
                    if path in shared_seen:
                        duplicate_keys.append(".".join(path))
                    shared_seen.add(path)
                    out_map[path] = [tokens[j]]
                j += 1
            if j >= end or tokens[j].value != ";":
                raise NixSyntaxError(f"Missing ';' after inherit at line {tok.line}")
            i = j + 1
            continue

        # Parse dotted attrpath up to '='
        key_parts: list[str] = []
        j = i
        while j < end:
            cur = tokens[j]
            if cur.kind in ("IDENT", "STR"):
                key_parts.append(cur.value)
                j += 1
                if j < end and tokens[j].kind == "SYM" and tokens[j].value == ".":
                    j += 1
                    continue
                break
            raise NixSyntaxError(
                f"Expected attribute name at {cur.line}:{cur.col}, found {cur.value!r}"
            )
        if not key_parts or j >= end or not (tokens[j].kind == "SYM" and tokens[j].value == "="):
            raise NixSyntaxError(f"Expected '=' after attribute {'.'.join(key_parts)!r} at line {tok.line}")
        j += 1  # consume '='

        # Scan RHS expression until ';' at depth 0 (skipping ';' belonging to `with`, `assert`, or nested `let ... in`)
        expr_start = j
        depth = 0
        let_depth = 0
        expr_semi_depth = 0
        while j < end:
            t = tokens[j]
            prev_is_dot = j > expr_start and tokens[j - 1].kind == "SYM" and tokens[j - 1].value == "."
            next_is_attr_or_eq = (
                j + 1 < end and tokens[j + 1].kind == "SYM" and tokens[j + 1].value in (".", "=")
            )
            if t.kind == "SYM" and t.value in ("{", "[", "(", "${"):
                depth += 1
            elif t.kind == "SYM" and t.value in ("}", "]", ")"):
                depth -= 1
                if depth < 0:
                    raise NixSyntaxError(f"Unexpected '{t.value}' in binding at {t.line}:{t.col}")
            elif t.kind == "SYM" and t.value == "=" and depth == 0 and let_depth == 0:
                raise NixSyntaxError(
                    f"Unexpected '=' in binding {'.'.join(key_parts)!r} at {t.line}:{t.col} (missing ';')"
                )
            elif depth == 0 and t.kind == "IDENT" and not prev_is_dot and not next_is_attr_or_eq:
                if t.value == "let":
                    let_depth += 1
                elif t.value == "in" and let_depth > 0:
                    let_depth -= 1
                elif t.value in ("with", "assert") and let_depth == 0:
                    expr_semi_depth += 1
            elif t.kind == "SYM" and t.value == ";" and depth == 0:
                if let_depth > 0:
                    pass
                elif expr_semi_depth > 0:
                    expr_semi_depth -= 1
                else:
                    break
            j += 1
        if j >= end or not (tokens[j].kind == "SYM" and tokens[j].value == ";"):
            raise NixSyntaxError(f"Missing ';' for binding {'.'.join(key_parts)} opened at line {tok.line}")

        expr_tokens = tokens[expr_start:j]
        if not expr_tokens:
            raise NixSyntaxError(f"Empty expression for binding {'.'.join(key_parts)!r} at line {tok.line}")
        full_path = prefix + tuple(key_parts)
        if full_path in shared_seen:
            duplicate_keys.append(".".join(full_path))
        shared_seen.add(full_path)
        out_map[full_path] = expr_tokens

        # If RHS is an attrset (optionally wrapped in rec / let..in / with..; or merged with //),
        # recurse using the shared seen_paths set to index nested attrs and catch split duplicates.
        unwrapped = _unwrap_rhs_attrset(expr_tokens, duplicate_keys)
        if unwrapped is not None:
            open_idx, end_idx, local_lets = unwrapped
            before_refs = {k: v for k, v in out_map.items() if k != full_path} if local_lets else {}
            _parse_attr_bindings(
                expr_tokens,
                open_idx + 1,
                end_idx - 1,
                full_path,
                out_map,
                duplicate_keys,
                stop_on_in=False,
                seen_paths=shared_seen,
            )
            if local_lets:
                for kpath in list(out_map.keys()):
                    if len(kpath) > len(full_path) and kpath[: len(full_path)] == full_path:
                        if out_map[kpath] is not before_refs.get(kpath):
                            out_map[kpath] = expand_nix_expr_tokens(out_map[kpath], local_lets)
            if end_idx < len(expr_tokens):
                _scan_nested_attrsets_for_dups(expr_tokens[end_idx:], duplicate_keys)
        else:
            # Also scan any nested `{ ... }` attrsets inside expressions
            _scan_nested_attrsets_for_dups(expr_tokens, duplicate_keys)

        i = j + 1
    return i


def _scan_nested_attrsets_for_dups(expr_tokens: list[NixToken], duplicate_keys: list[str]) -> None:
    i = 0
    n = len(expr_tokens)
    while i < n:
        if expr_tokens[i].kind == "SYM" and expr_tokens[i].value == "{":
            end_b = _match_bracket(expr_tokens, i, "{", "}")
            # Distinguish attrset `{ a = 1; }` from lambda `{ a, ... }:`
            if not (end_b < n and expr_tokens[end_b].kind == "SYM" and expr_tokens[end_b].value == ":"):
                # Only treat as attrset if it contains '=' at depth 0 inside it
                has_eq = False
                d = 0
                for k in range(i + 1, end_b - 1):
                    tk = expr_tokens[k]
                    if tk.kind == "SYM" and tk.value in ("{", "[", "(", "${"):
                        d += 1
                    elif tk.kind == "SYM" and tk.value in ("}", "]", ")"):
                        d -= 1
                    elif tk.kind == "SYM" and tk.value == "=" and d == 0:
                        has_eq = True
                        break
                if has_eq:
                    sub_map: dict[tuple[str, ...], list[NixToken]] = {}
                    _parse_attr_bindings(expr_tokens, i + 1, end_b - 1, (), sub_map, duplicate_keys)
            i = end_b
            continue
        i += 1
