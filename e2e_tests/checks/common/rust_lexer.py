"""Rust comment and literal stripping helper."""

from __future__ import annotations

import re


_CHAR_LIT_RE = re.compile(
    r"(?:b)?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|[^\n])|[^'\\\n])'"
)

_KNOWN_TARGET_OS: frozenset[str] = frozenset({
    "aix", "android", "cuda", "cygwin", "dragonfly", "emscripten", "espidf",
    "freebsd", "fuchsia", "haiku", "helenos", "hermit", "horizon", "hurd",
    "illumos", "ios", "l4re", "linux", "lynxos178", "macos", "managarm",
    "motor", "netbsd", "none", "nto", "nuttx", "openbsd", "psp", "psx",
    "redox", "rtems", "solaris", "solid_asp3", "teeos", "trusty", "tvos",
    "uefi", "unknown", "vexos", "visionos", "vita", "vxworks", "wasi",
    "watchos", "windows", "xous", "zkvm",
})


def _is_rust_ident_char(ch: str) -> bool:
    return ch.isalnum() or ch == "_"


def strip_rust_comments_and_strings(src: str) -> str:
    """Strip Rust comments (including nested /* */) and string/char literals.

    Preserves line count (`\\n`) and replaces strings with `""` and char literals
    with `' '` so code patterns like `extern "C"` become `extern ""` while
    preventing false positives inside strings/comments and keeping lifetimes
    like `'a` intact.
    """
    out: list[str] = []
    n = len(src)
    i = 0
    while i < n:
        ch = src[i]

        # Line comment
        if ch == "/" and i + 1 < n and src[i + 1] == "/":
            i += 2
            while i < n and src[i] != "\n":
                out.append(" ")
                i += 1
            continue

        # Nested block comment
        if ch == "/" and i + 1 < n and src[i + 1] == "*":
            depth = 1
            out.append("  ")
            i += 2
            while i < n and depth > 0:
                if src[i] == "/" and i + 1 < n and src[i + 1] == "*":
                    depth += 1
                    out.append("  ")
                    i += 2
                elif src[i] == "*" and i + 1 < n and src[i + 1] == "/":
                    depth -= 1
                    out.append("  ")
                    i += 2
                elif src[i] == "\n":
                    out.append("\n")
                    i += 1
                else:
                    out.append(" ")
                    i += 1
            continue

        # Raw strings: r"...", r#"..."#, br#"..."#, cr#"..."#
        raw_prefix = 0
        if i == 0 or not _is_rust_ident_char(src[i - 1]):
            if src[i : i + 2] in ("br", "cr"):
                raw_prefix = 2
            elif ch == "r":
                raw_prefix = 1
        if raw_prefix:
            j = i + raw_prefix
            hashes = 0
            while j < n and src[j] == "#":
                hashes += 1
                j += 1
            if j < n and src[j] == '"':
                j += 1
                nl_count = 0
                closing = '"' + ("#" * hashes)
                while j < n:
                    if src.startswith(closing, j):
                        j += len(closing)
                        break
                    if src[j] == "\n":
                        nl_count += 1
                    j += 1
                out.append('""' + ("\n" * nl_count))
                i = j
                continue

        # Byte or C string: b"..." or c"..."
        if src[i : i + 2] in ('b"', 'c"') and (i == 0 or not _is_rust_ident_char(src[i - 1])):
            j = i + 2
            nl_count = 0
            while j < n:
                if src[j] == "\\":
                    if j + 1 < n and src[j + 1] == "\n":
                        nl_count += 1
                    j += 2
                    continue
                if src[j] == '"':
                    j += 1
                    break
                if src[j] == "\n":
                    nl_count += 1
                j += 1
            out.append('""' + ("\n" * nl_count))
            i = j
            continue

        # Normal string "..."
        if ch == '"':
            j = i + 1
            nl_count = 0
            has_escape = False
            content_end = j
            while j < n:
                if src[j] == "\\":
                    has_escape = True
                    if j + 1 < n and src[j + 1] == "\n":
                        nl_count += 1
                    j += 2
                    continue
                if src[j] == '"':
                    content_end = j
                    j += 1
                    break
                if src[j] == "\n":
                    nl_count += 1
                j += 1
            else:
                content_end = j
            lit_val = src[i + 1 : content_end] if (not has_escape and nl_count == 0) else ""
            if (
                lit_val in _KNOWN_TARGET_OS
                and re.search(r"#\s*!?\s*\[\s*cfg\s*\([^]]*\btarget_os\s*=\s*$", "".join(out[-256:]))
            ):
                out.append(f'"{lit_val}"')
            else:
                out.append('""' + ("\n" * nl_count))
            i = j
            continue

        # Char / byte literal (avoid confusing lifetimes like 'a or 'static)
        if (ch == "b" and i + 1 < n and src[i + 1] == "'" and (i == 0 or not _is_rust_ident_char(src[i - 1]))) or ch == "'":
            m = _CHAR_LIT_RE.match(src, i)
            if m is not None:
                out.append("' '")
                i = m.end()
                continue

        out.append(ch)
        i += 1

    return "".join(out)
