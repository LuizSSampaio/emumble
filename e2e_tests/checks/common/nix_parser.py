"""Top-level Nix file parser producing NixExprSummary."""

from __future__ import annotations

from dataclasses import dataclass

from .nix_bindings import _match_bracket, _parse_attr_bindings
from .nix_lexer import NixSyntaxError, NixToken, lex_nix


@dataclass
class NixExprSummary:
    tokens: list[NixToken]
    let_bindings: dict[str, list[NixToken]]
    top_attrs: dict[tuple[str, ...], list[NixToken]]
    duplicate_keys: list[str]
    has_lambda_header: bool
    has_top_attrset: bool


def parse_nix_file(text: str) -> NixExprSummary:
    tokens = lex_nix(text)
    if not tokens:
        raise NixSyntaxError("Empty Nix file")

    n = len(tokens)
    i = 0
    has_lambda = False

    # Check optional lambda header: `{ ... }:` or `arg @ { ... }:` or `{ ... } @ arg:` or `pkgs:`
    if tokens[i].kind == "SYM" and tokens[i].value == "{":
        end_hdr = _match_bracket(tokens, i, "{", "}")
        j = end_hdr
        if j + 1 < n and tokens[j].kind == "SYM" and tokens[j].value == "@" and tokens[j + 1].kind == "IDENT":
            j += 2
        if j < n and tokens[j].kind == "SYM" and tokens[j].value == ":":
            has_lambda = True
            i = j + 1
    elif tokens[i].kind == "IDENT":
        if i + 1 < n and tokens[i + 1].kind == "SYM" and tokens[i + 1].value == ":":
            has_lambda = True
            i += 2
        elif (
            i + 2 < n
            and tokens[i + 1].kind == "SYM"
            and tokens[i + 1].value == "@"
            and tokens[i + 2].kind == "SYM"
            and tokens[i + 2].value == "{"
        ):
            end_hdr = _match_bracket(tokens, i + 2, "{", "}")
            if end_hdr < n and tokens[end_hdr].kind == "SYM" and tokens[end_hdr].value == ":":
                has_lambda = True
                i = end_hdr + 1

    let_bindings: dict[str, list[NixToken]] = {}
    duplicate_keys: list[str] = []

    if i < n and tokens[i].kind == "IDENT" and tokens[i].value == "let":
        let_flat: dict[tuple[str, ...], list[NixToken]] = {}
        next_i = _parse_attr_bindings(tokens, i + 1, n, (), let_flat, duplicate_keys, stop_on_in=True)
        # Verify 'in' was actually consumed
        if next_i <= i + 1 or tokens[next_i - 1].value != "in":
            raise NixSyntaxError("Missing 'in' for 'let' expression")
        for kpath, vtoks in let_flat.items():
            if len(kpath) == 1:
                let_bindings[kpath[0]] = vtoks
        i = next_i

    top_attrs: dict[tuple[str, ...], list[NixToken]] = {}
    has_top_attrset = False
    if i < n and tokens[i].kind == "SYM" and tokens[i].value == "{":
        end_top = _match_bracket(tokens, i, "{", "}")
        if end_top != n:
            raise NixSyntaxError(f"Unexpected trailing tokens after top-level attrset at line {tokens[end_top].line}")
        has_top_attrset = True
        _parse_attr_bindings(tokens, i + 1, end_top - 1, (), top_attrs, duplicate_keys)
    else:
        raise NixSyntaxError("Expected top-level Nix attribute set '{ ... }'")

    return NixExprSummary(
        tokens=tokens,
        let_bindings=let_bindings,
        top_attrs=top_attrs,
        duplicate_keys=duplicate_keys,
        has_lambda_header=has_lambda,
        has_top_attrset=has_top_attrset,
    )
