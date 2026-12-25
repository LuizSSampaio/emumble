"""Nix lexer supporting comments, strings, indented strings, and antiquotations."""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Literal


@dataclass(frozen=True)
class NixToken:
    kind: Literal["IDENT", "STR", "SYM", "NUM", "PATH"]
    value: str
    line: int
    col: int


class NixSyntaxError(Exception):
    pass


def lex_nix(text: str) -> list[NixToken]:
    """Lex Nix source handling comments, strings, indented strings, and ${...} antiquotations."""
    tokens: list[NixToken] = []
    n = len(text)
    i = 0
    line = 1
    line_start = 0

    # Stack items: (delim, open_line, open_col, resume_str_mode)
    # resume_str_mode is None for normal brackets or '"' / "''" for "${".
    stack: list[tuple[str, int, int, str | None]] = []
    str_mode: str | None = None
    str_open_line = 1
    str_open_col = 1

    def _col(pos: int) -> int:
        return pos - line_start + 1

    def _advance(count: int) -> None:
        nonlocal i, line, line_start
        for _ in range(count):
            if i < n and text[i] == "\n":
                line += 1
                line_start = i + 1
            i += 1

    str_buf: list[str] = []

    while i < n or str_mode is not None:
        if str_mode == '"':
            if i >= n:
                raise NixSyntaxError(f'Unclosed "..." string opened at {str_open_line}:{str_open_col}')
            if text[i] == '"':
                tokens.append(NixToken("STR", "".join(str_buf), str_open_line, str_open_col))
                str_buf.clear()
                str_mode = None
                _advance(1)
                continue
            if text[i] == "\\":
                if i + 1 >= n:
                    raise NixSyntaxError(f'Trailing backslash in "..." string at {line}:{_col(i)}')
                esc = text[i + 1]
                mapping = {"n": "\n", "r": "\r", "t": "\t", '"': '"', "\\": "\\", "$": "$"}
                str_buf.append(mapping.get(esc, esc))
                _advance(2)
                continue
            if text[i : i + 2] == "${":
                tokens.append(NixToken("STR", "".join(str_buf), str_open_line, str_open_col))
                str_buf.clear()
                stack.append(("${", line, _col(i), '"'))
                tokens.append(NixToken("SYM", "${", line, _col(i)))
                str_mode = None
                _advance(2)
                continue
            str_buf.append(text[i])
            _advance(1)
            continue

        if str_mode == "''":
            if i >= n:
                raise NixSyntaxError(f"Unclosed ''...'' string opened at {str_open_line}:{str_open_col}")
            if text.startswith("'''", i):
                str_buf.append("''")
                _advance(3)
                continue
            if text.startswith("''$", i):
                str_buf.append("$")
                _advance(3)
                continue
            if text.startswith("''\\", i):
                if i + 4 > n:
                    raise NixSyntaxError(f"Incomplete ''\\ escape in indented string at {line}:{_col(i)}")
                esc = text[i + 3]
                mapping = {"n": "\n", "r": "\r", "t": "\t"}
                str_buf.append(mapping.get(esc, esc))
                _advance(4)
                continue
            if text[i : i + 2] == "${":
                tokens.append(NixToken("STR", "".join(str_buf), str_open_line, str_open_col))
                str_buf.clear()
                stack.append(("${", line, _col(i), "''"))
                tokens.append(NixToken("SYM", "${", line, _col(i)))
                str_mode = None
                _advance(2)
                continue
            if text.startswith("''", i):
                tokens.append(NixToken("STR", "".join(str_buf), str_open_line, str_open_col))
                str_buf.clear()
                str_mode = None
                _advance(2)
                continue
            str_buf.append(text[i])
            _advance(1)
            continue

        # Normal Nix lexing mode
        if i >= n:
            break
        ch = text[i]
        if ch.isspace():
            _advance(1)
            continue

        # Line comment
        if ch == "#":
            while i < n and text[i] != "\n":
                _advance(1)
            continue

        # Block comment (non-nested in Nix)
        if text[i : i + 2] == "/*":
            open_l, open_c = line, _col(i)
            _advance(2)
            closed = False
            while i < n:
                if text[i : i + 2] == "*/":
                    _advance(2)
                    closed = True
                    break
                _advance(1)
            if not closed:
                raise NixSyntaxError(f"Unclosed /* ... */ block comment opened at {open_l}:{open_c}")
            continue

        # Double-quoted string
        if ch == '"':
            str_mode = '"'
            str_open_line = line
            str_open_col = _col(i)
            str_buf.clear()
            _advance(1)
            continue

        # Indented string ''...''
        if text[i : i + 2] == "''":
            str_mode = "''"
            str_open_line = line
            str_open_col = _col(i)
            str_buf.clear()
            _advance(2)
            continue

        # Opening delimiters
        if ch in "{[(":
            stack.append((ch, line, _col(i), None))
            tokens.append(NixToken("SYM", ch, line, _col(i)))
            _advance(1)
            continue

        # Closing delimiters
        if ch in "}])":
            if not stack:
                raise NixSyntaxError(f"Unmatched closing '{ch}' at {line}:{_col(i)}")
            top_delim, open_l, open_c, resume = stack.pop()
            expected = {"{": "}", "[": "]", "(": ")", "${": "}"}[top_delim]
            if ch != expected:
                raise NixSyntaxError(
                    f"Mismatched delimiter '{ch}' at {line}:{_col(i)} (expected '{expected}' for '{top_delim}' opened at {open_l}:{open_c})"
                )
            tokens.append(NixToken("SYM", ch, line, _col(i)))
            _advance(1)
            if resume is not None:
                str_mode = resume
                str_open_line = line
                str_open_col = _col(i)
                str_buf.clear()
            continue

        # Ellipsis ...
        if text[i : i + 3] == "...":
            tokens.append(NixToken("SYM", "...", line, _col(i)))
            _advance(3)
            continue

        # Two-char symbols
        if text[i : i + 2] in ("++", "==", "!=", "<=", ">=", "&&", "||", "//", "->"):
            tokens.append(NixToken("SYM", text[i : i + 2], line, _col(i)))
            _advance(2)
            continue

        # Path literal (e.g. ./foo, ../foo, /foo/bar, ~/foo)
        path_m = re.match(r"(?:~|\.{1,2})?(?:/[A-Za-z0-9._+-]+)+/?", text[i:])
        if path_m and (i == 0 or text[i - 1].isspace() or text[i - 1] in "(=[:,;{"):
            val = path_m.group(0)
            tokens.append(NixToken("PATH", val, line, _col(i)))
            _advance(len(val))
            continue

        # Number
        num_m = re.match(r"[0-9]+(?:\.[0-9]+)?", text[i:])
        if num_m:
            val = num_m.group(0)
            tokens.append(NixToken("NUM", val, line, _col(i)))
            _advance(len(val))
            continue

        # Identifier
        ident_m = re.match(r"[A-Za-z_][A-Za-z0-9_'-]*", text[i:])
        if ident_m:
            val = ident_m.group(0)
            tokens.append(NixToken("IDENT", val, line, _col(i)))
            _advance(len(val))
            continue

        # Single-char operators/punctuation
        if ch in "=;:.,@?+-*/<>!":
            tokens.append(NixToken("SYM", ch, line, _col(i)))
            _advance(1)
            continue

        raise NixSyntaxError(f"Unexpected character {ch!r} at {line}:{_col(i)}")

    if stack:
        top_delim, open_l, open_c, _ = stack[-1]
        raise NixSyntaxError(f"Unclosed delimiter '{top_delim}' opened at {open_l}:{open_c}")
    return tokens
