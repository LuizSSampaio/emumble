"""Pure-Python YAML subset parser for GitHub Actions workflows and devenv.yaml."""

from __future__ import annotations

import re
from typing import Any

from .yaml_lex import (
    YamlParseError,
    _has_unclosed_quote_or_bracket,
    _split_yaml_mapping_line,
    _strip_yaml_comment,
)
from .yaml_scalars import _parse_yaml_scalar, _read_yaml_block_scalar


def parse_yaml_subset(text: str) -> Any:
    """Parse YAML subset sufficient for GitHub Actions workflows and devenv.yaml."""
    raw_lines = text.splitlines()
    # Pre-validate no leading tabs on structural lines, collect processed line tuples:
    # We'll work over raw_lines by index so block scalars preserve exact indentation/content.
    n = len(raw_lines)

    def _next_content_idx(idx: int) -> int:
        while idx < n:
            raw = raw_lines[idx]
            indent = len(raw) - len(raw.lstrip(" \t"))
            if "\t" in raw[:indent]:
                raise YamlParseError(f"Line {idx + 1}: tab character in indentation")
            stripped = _strip_yaml_comment(raw).strip()
            if not stripped or stripped in ("---", "..."):
                idx += 1
                continue
            return idx
        return n

    def _line_indent(idx: int) -> int:
        raw = raw_lines[idx]
        lead = len(raw) - len(raw.lstrip(" \t"))
        if "\t" in raw[:lead]:
            raise YamlParseError(f"Line {idx + 1}: tab character in indentation")
        return lead

    def _read_block_scalar(start_idx: int, parent_indent: int, indicator: str) -> tuple[str, int]:
        return _read_yaml_block_scalar(raw_lines, start_idx, parent_indent, indicator)

    def _consume_flow_continuation(start_idx: int, initial_val: str) -> tuple[str, int]:
        buf = initial_val
        idx = start_idx
        while True:
            unclosed_q, brackets = _has_unclosed_quote_or_bracket(buf)
            if not unclosed_q and brackets == 0:
                return buf, idx
            if idx >= n:
                raise YamlParseError(f"Line {start_idx}: unclosed flow collection or quote")
            nxt = _strip_yaml_comment(raw_lines[idx]).strip()
            buf = f"{buf} {nxt}".strip()
            idx += 1

    def _is_seq_line(line_text: str) -> bool:
        return line_text == "-" or line_text.startswith("- ")

    def _parse_block_scalar_header(val_raw: str) -> str | None:
        if re.fullmatch(r"[|>][+-]?[1-9]?", val_raw) or re.fullmatch(r"[|>][1-9]?[+-]?", val_raw):
            return val_raw
        return None

    def _parse_sequence(idx: int, seq_indent: int) -> tuple[list[Any], int]:
        items: list[Any] = []
        while True:
            idx = _next_content_idx(idx)
            if idx >= n:
                break
            ind = _line_indent(idx)
            if ind < seq_indent:
                break
            if ind > seq_indent:
                raise YamlParseError(f"Line {idx + 1}: unexpected indentation {ind} (expected {seq_indent})")
            content = _strip_yaml_comment(raw_lines[idx]).lstrip()
            if not _is_seq_line(content):
                break

            rest = content[1:].lstrip(" ")
            dash_offset = len(content) - len(rest) if rest else 2
            item_lineno = idx + 1
            idx += 1

            if not rest:
                nxt = _next_content_idx(idx)
                if nxt >= n or _line_indent(nxt) <= seq_indent:
                    items.append(None)
                else:
                    val, idx = _parse_node(nxt, _line_indent(nxt))
                    items.append(val)
                continue

            bs = _parse_block_scalar_header(rest)
            if bs is not None:
                val, idx = _read_block_scalar(idx, seq_indent, bs)
                items.append(val)
                continue

            kv = _split_yaml_mapping_line(rest, item_lineno)
            if kv is not None:
                map_indent = seq_indent + dash_offset
                k_raw, v_raw = kv
                key = _parse_yaml_scalar(k_raw, item_lineno, allow_yaml11_on_bool=True)
                mapping: dict[Any, Any] = {}
                bs_v = _parse_block_scalar_header(v_raw)
                if bs_v is not None:
                    mapping[key], idx = _read_block_scalar(idx, map_indent, bs_v)
                elif v_raw:
                    full_v, idx = _consume_flow_continuation(idx, v_raw)
                    mapping[key] = _parse_yaml_scalar(full_v, item_lineno)
                else:
                    nxt = _next_content_idx(idx)
                    if nxt < n:
                        n_ind = _line_indent(nxt)
                        n_txt = _strip_yaml_comment(raw_lines[nxt]).lstrip()
                        if n_ind > map_indent or (n_ind == map_indent and _is_seq_line(n_txt)):
                            mapping[key], idx = _parse_node(nxt, n_ind)
                        else:
                            mapping[key] = None
                    else:
                        mapping[key] = None

                # Continue parsing sibling keys at map_indent
                more_map, idx = _parse_mapping_entries(idx, map_indent, existing=mapping)
                items.append(more_map)
                continue

            full_val, idx = _consume_flow_continuation(idx, rest)
            items.append(_parse_yaml_scalar(full_val, item_lineno))
        return items, idx

    def _parse_mapping_entries(
        idx: int,
        map_indent: int,
        existing: dict[Any, Any] | None = None,
    ) -> tuple[dict[Any, Any], int]:
        mapping: dict[Any, Any] = existing if existing is not None else {}
        while True:
            idx = _next_content_idx(idx)
            if idx >= n:
                break
            ind = _line_indent(idx)
            if ind < map_indent:
                break
            if ind > map_indent:
                raise YamlParseError(f"Line {idx + 1}: unexpected indentation {ind} (expected {map_indent})")
            content = _strip_yaml_comment(raw_lines[idx]).lstrip()
            if _is_seq_line(content):
                break
            lineno = idx + 1
            kv = _split_yaml_mapping_line(content, lineno)
            if kv is None:
                raise YamlParseError(f"Line {lineno}: expected 'key: value' mapping entry, got {content!r}")
            k_raw, v_raw = kv
            key = _parse_yaml_scalar(k_raw, lineno, allow_yaml11_on_bool=True)
            if key in mapping:
                raise YamlParseError(f"Line {lineno}: duplicate mapping key {key!r}")
            idx += 1

            bs = _parse_block_scalar_header(v_raw)
            if bs is not None:
                mapping[key], idx = _read_block_scalar(idx, map_indent, bs)
            elif v_raw:
                full_v, idx = _consume_flow_continuation(idx, v_raw)
                mapping[key] = _parse_yaml_scalar(full_v, lineno)
            else:
                nxt = _next_content_idx(idx)
                if nxt >= n:
                    mapping[key] = None
                else:
                    n_ind = _line_indent(nxt)
                    n_txt = _strip_yaml_comment(raw_lines[nxt]).lstrip()
                    if n_ind > map_indent or (n_ind == map_indent and _is_seq_line(n_txt)):
                        mapping[key], idx = _parse_node(nxt, n_ind)
                    else:
                        mapping[key] = None
        return mapping, idx

    def _parse_node(idx: int, expected_indent: int) -> tuple[Any, int]:
        idx = _next_content_idx(idx)
        if idx >= n:
            return None, idx
        content = _strip_yaml_comment(raw_lines[idx]).lstrip()
        if _is_seq_line(content):
            return _parse_sequence(idx, expected_indent)
        if _split_yaml_mapping_line(content, idx + 1) is not None:
            return _parse_mapping_entries(idx, expected_indent)
        full_val, next_i = _consume_flow_continuation(idx + 1, content)
        return _parse_yaml_scalar(full_val, idx + 1), next_i

    first = _next_content_idx(0)
    if first >= n:
        return None
    root_indent = _line_indent(first)
    doc, end_idx = _parse_node(first, root_indent)
    leftover = _next_content_idx(end_idx)
    if leftover < n:
        raise YamlParseError(f"Line {leftover + 1}: unexpected trailing YAML content")
    return doc
