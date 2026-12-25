"""YAML line lexing, comment stripping, and flow-delimiter helpers."""

from __future__ import annotations


class YamlParseError(Exception):
    pass


def _strip_yaml_comment(line: str) -> str:
    in_sq = False
    in_dq = False
    i = 0
    n = len(line)
    while i < n:
        ch = line[i]
        if ch == "'" and not in_dq:
            if in_sq and i + 1 < n and line[i + 1] == "'":
                i += 2
                continue
            in_sq = not in_sq
        elif ch == '"' and not in_sq:
            in_dq = not in_dq
        elif ch == "\\" and in_dq:
            i += 2
            continue
        elif ch == "#" and not in_sq and not in_dq:
            if i == 0 or line[i - 1].isspace():
                return line[:i].rstrip()
        i += 1
    return line


def _has_unclosed_quote_or_bracket(text: str) -> tuple[bool, int]:
    in_sq = False
    in_dq = False
    brackets = 0
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch == "'" and not in_dq:
            if in_sq and i + 1 < n and text[i + 1] == "'":
                i += 2
                continue
            in_sq = not in_sq
        elif ch == '"' and not in_sq:
            in_dq = not in_dq
        elif ch == "\\" and in_dq:
            i += 2
            continue
        elif not in_sq and not in_dq:
            if ch in "[{":
                brackets += 1
            elif ch in "]}":
                brackets -= 1
                if brackets < 0:
                    raise YamlParseError(f"Unexpected closing '{ch}' in flow collection")
        i += 1
    return (in_sq or in_dq), brackets


def _split_yaml_mapping_line(text: str, lineno: int) -> tuple[str, str] | None:
    """Split `key: value` outside quotes/brackets. Returns None if not a mapping line."""
    in_sq = False
    in_dq = False
    brackets = 0
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch == "'" and not in_dq:
            if in_sq and i + 1 < n and text[i + 1] == "'":
                i += 2
                continue
            in_sq = not in_sq
        elif ch == '"' and not in_sq:
            in_dq = not in_dq
        elif ch == "\\" and in_dq:
            i += 2
            continue
        elif not in_sq and not in_dq:
            if ch in "[{":
                brackets += 1
            elif ch in "]}":
                brackets -= 1
            elif ch == ":" and brackets == 0:
                if i + 1 == n or text[i + 1].isspace():
                    key_raw = text[:i].strip()
                    val_raw = text[i + 1 :].strip()
                    if not key_raw:
                        raise YamlParseError(f"Line {lineno}: empty mapping key")
                    return key_raw, val_raw
        i += 1
    if in_sq or in_dq:
        raise YamlParseError(f"Line {lineno}: unclosed quoted string")
    if brackets != 0:
        raise YamlParseError(f"Line {lineno}: unclosed flow delimiter")
    return None


def _split_flow_items(inner: str, lineno: int) -> list[str]:
    items: list[str] = []
    cur: list[str] = []
    in_sq = False
    in_dq = False
    brackets = 0
    i = 0
    n = len(inner)
    while i < n:
        ch = inner[i]
        if ch == "'" and not in_dq:
            if in_sq and i + 1 < n and inner[i + 1] == "'":
                cur.append("''")
                i += 2
                continue
            in_sq = not in_sq
            cur.append(ch)
        elif ch == '"' and not in_sq:
            in_dq = not in_dq
            cur.append(ch)
        elif ch == "\\" and in_dq:
            cur.append(inner[i : i + 2])
            i += 2
            continue
        elif not in_sq and not in_dq:
            if ch in "[{":
                brackets += 1
                cur.append(ch)
            elif ch in "]}":
                brackets -= 1
                if brackets < 0:
                    raise YamlParseError(f"Line {lineno}: extra closing '{ch}' in flow collection")
                cur.append(ch)
            elif ch == "," and brackets == 0:
                piece = "".join(cur).strip()
                if not piece:
                    raise YamlParseError(f"Line {lineno}: empty item before ',' in flow collection")
                items.append(piece)
                cur.clear()
            else:
                cur.append(ch)
        else:
            cur.append(ch)
        i += 1
    if in_sq or in_dq or brackets != 0:
        raise YamlParseError(f"Line {lineno}: unclosed flow collection")
    tail = "".join(cur).strip()
    if tail:
        items.append(tail)
    return items
