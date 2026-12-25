"""YAML scalar, flow-collection, and block-scalar parsing helpers."""

from __future__ import annotations

import re
from typing import Any

from .yaml_lex import YamlParseError, _split_flow_items, _split_yaml_mapping_line


def _parse_yaml_scalar(raw: str, lineno: int, allow_yaml11_on_bool: bool = False) -> Any:
    s = raw.strip()
    if s == "" or s in ("null", "Null", "NULL", "~"):
        return None
    if s.startswith("'"):
        out_sq: list[str] = []
        i = 1
        closed = False
        while i < len(s):
            if s[i] == "'":
                if i + 1 < len(s) and s[i + 1] == "'":
                    out_sq.append("'")
                    i += 2
                    continue
                if i != len(s) - 1:
                    raise YamlParseError(
                        f"Line {lineno}: unexpected trailing content after single-quoted scalar {s!r}"
                    )
                closed = True
                break
            out_sq.append(s[i])
            i += 1
        if not closed:
            raise YamlParseError(f"Line {lineno}: unclosed quoted scalar {s!r}")
        return "".join(out_sq)
    if s.startswith('"'):
        out_dq: list[str] = []
        i = 1
        closed = False
        while i < len(s):
            if s[i] == "\\" and i + 1 < len(s):
                esc = s[i + 1]
                out_dq.append({"n": "\n", "r": "\r", "t": "\t", "\\": "\\", '"': '"'}.get(esc, esc))
                i += 2
                continue
            if s[i] == '"':
                if i != len(s) - 1:
                    raise YamlParseError(
                        f"Line {lineno}: unexpected trailing content after double-quoted scalar {s!r}"
                    )
                closed = True
                break
            out_dq.append(s[i])
            i += 1
        if not closed:
            raise YamlParseError(f"Line {lineno}: unclosed quoted scalar {s!r}")
        return "".join(out_dq)

    if s.startswith("["):
        return _parse_yaml_flow_list(s, lineno)
    if s.startswith("{"):
        return _parse_yaml_flow_map(s, lineno)

    if s in ("true", "True", "TRUE"):
        return True
    if s in ("false", "False", "FALSE"):
        return False
    if allow_yaml11_on_bool and s in ("on", "On", "ON"):
        return True
    if re.fullmatch(r"-?[0-9]+", s):
        return int(s)
    if re.fullmatch(r"-?[0-9]+\.[0-9]+", s):
        return float(s)
    return s


def _parse_yaml_flow_list(s: str, lineno: int) -> list[Any]:
    if not s.endswith("]"):
        raise YamlParseError(f"Line {lineno}: unclosed flow sequence '['")
    inner = s[1:-1].strip()
    if not inner:
        return []
    return [_parse_yaml_scalar(item, lineno) for item in _split_flow_items(inner, lineno)]


def _parse_yaml_flow_map(s: str, lineno: int) -> dict[Any, Any]:
    if not s.endswith("}"):
        raise YamlParseError(f"Line {lineno}: unclosed flow mapping '{{'")
    inner = s[1:-1].strip()
    if not inner:
        return {}
    result: dict[Any, Any] = {}
    for entry in _split_flow_items(inner, lineno):
        kv = _split_yaml_mapping_line(entry, lineno)
        if kv is None:
            raise YamlParseError(f"Line {lineno}: invalid flow map entry {entry!r}")
        k_raw, v_raw = kv
        key = _parse_yaml_scalar(k_raw, lineno, allow_yaml11_on_bool=True)
        result[key] = _parse_yaml_scalar(v_raw, lineno)
    return result


def _read_yaml_block_scalar(
    raw_lines: list[str],
    start_idx: int,
    parent_indent: int,
    indicator: str,
) -> tuple[str, int]:
    n = len(raw_lines)
    fold = indicator.startswith(">")
    chomp = "clip"
    if "-" in indicator:
        chomp = "strip"
    elif "+" in indicator:
        chomp = "keep"
    explicit_m = re.search(r"([1-9])", indicator)
    explicit_offset = int(explicit_m.group(1)) if explicit_m else None

    idx = start_idx
    content_lines: list[str] = []
    base_indent: int | None = (parent_indent + explicit_offset) if explicit_offset else None

    while idx < n:
        raw = raw_lines[idx]
        if not raw.strip():
            content_lines.append("")
            idx += 1
            continue
        lead_spaces = len(raw) - len(raw.lstrip(" "))
        if "\t" in raw[:lead_spaces]:
            raise YamlParseError(f"Line {idx + 1}: tab character in indentation")
        if base_indent is None:
            if lead_spaces <= parent_indent:
                break
            base_indent = lead_spaces
        elif lead_spaces < base_indent:
            break
        content_lines.append(raw[base_indent:] if len(raw) >= base_indent else "")
        idx += 1

    # Trim trailing empty lines according to chomp mode
    if chomp == "strip":
        while content_lines and content_lines[-1] == "":
            content_lines.pop()
        suffix = ""
    elif chomp == "keep":
        suffix = "\n" if content_lines else ""
    else:  # clip
        while content_lines and content_lines[-1] == "":
            content_lines.pop()
        suffix = "\n" if content_lines else ""

    if fold:
        folded: list[str] = []
        for k, ln in enumerate(content_lines):
            if k == 0:
                folded.append(ln)
            elif ln == "" or content_lines[k - 1] == "":
                folded.append("\n" + ln)
            else:
                folded.append(" " + ln)
        return "".join(folded) + suffix, idx
    return "\n".join(content_lines) + suffix, idx
