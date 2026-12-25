"""TOML loading and Cargo metadata graph helpers."""

from __future__ import annotations

import tomllib
from pathlib import Path
from typing import Any


def load_toml(path: Path) -> tuple[dict[str, Any] | None, str | None]:
    if not path.is_file():
        return None, f"Missing file: {path}"
    try:
        with path.open("rb") as fh:
            data = tomllib.load(fh)
        if not isinstance(data, dict):
            return None, f"TOML root is not a table in {path}"
        return data, None
    except (OSError, tomllib.TOMLDecodeError) as exc:
        return None, f"Failed to parse TOML {path}: {exc}"


def build_metadata_maps(
    metadata: dict[str, Any],
) -> tuple[dict[str, dict[str, Any]], dict[str, dict[str, Any]], dict[str, dict[str, Any]]]:
    id_to_pkg: dict[str, dict[str, Any]] = {}
    for pkg in metadata.get("packages", []):
        if isinstance(pkg, dict) and "id" in pkg:
            id_to_pkg[pkg["id"]] = pkg

    ws_name_to_pkg: dict[str, dict[str, Any]] = {}
    for member_id in metadata.get("workspace_members", []):
        pkg = id_to_pkg.get(member_id)
        if pkg is not None:
            ws_name_to_pkg[pkg["name"]] = pkg

    id_to_node: dict[str, dict[str, Any]] = {}
    resolve = metadata.get("resolve") or {}
    if isinstance(resolve, dict):
        for node in resolve.get("nodes", []):
            if isinstance(node, dict) and "id" in node:
                id_to_node[node["id"]] = node

    return id_to_pkg, ws_name_to_pkg, id_to_node


def reachable_pkg_ids(
    start_id: str,
    id_to_node: dict[str, dict[str, Any]],
    only_normal: bool = False,
) -> set[str]:
    visited: set[str] = set()
    stack: list[str] = []

    def _enqueue_from(nid: str) -> None:
        node = id_to_node.get(nid)
        if not node:
            return
        for dep in node.get("deps", []):
            if only_normal:
                kinds = [dk.get("kind") for dk in dep.get("dep_kinds", [])]
                if kinds and None not in kinds:
                    continue
            target_id = dep.get("pkg")
            if target_id and target_id not in visited:
                visited.add(target_id)
                stack.append(target_id)

    _enqueue_from(start_id)
    while stack:
        curr = stack.pop()
        _enqueue_from(curr)
    visited.discard(start_id)
    return visited


def find_resolve_cycles(metadata: dict[str, Any]) -> list[list[str]]:
    id_to_pkg, _, id_to_node = build_metadata_maps(metadata)
    color: dict[str, int] = {}  # 0=unvisited, 1=visiting, 2=done
    path: list[str] = []
    cycles: list[list[str]] = []

    def _pkg_label(pkg_id: str) -> str:
        pkg = id_to_pkg.get(pkg_id)
        if pkg:
            return f"{pkg.get('name')}@{pkg.get('version')}"
        return pkg_id

    for start_id in id_to_node:
        if color.get(start_id, 0) != 0:
            continue
        stack: list[tuple[str, int]] = [(start_id, 0)]
        while stack:
            nid, idx = stack[-1]
            if idx == 0:
                color[nid] = 1
                path.append(nid)
            deps = id_to_node.get(nid, {}).get("deps", [])
            if idx < len(deps):
                stack[-1] = (nid, idx + 1)
                nxt = deps[idx].get("pkg")
                if not nxt:
                    continue
                nxt_color = color.get(nxt, 0)
                if nxt_color == 1:
                    cyc_start = path.index(nxt) if nxt in path else 0
                    cyc = [_pkg_label(p) for p in path[cyc_start:]] + [_pkg_label(nxt)]
                    cycles.append(cyc)
                elif nxt_color == 0 and nxt in id_to_node:
                    stack.append((nxt, 0))
            else:
                color[nid] = 2
                if path and path[-1] == nid:
                    path.pop()
                stack.pop()
    return cycles


def iter_dep_specs(toml_data: dict[str, Any]) -> list[tuple[str, str, Any]]:
    """Yield (section_name, dep_name, spec) for all dependency tables in a Cargo.toml."""
    found: list[tuple[str, str, Any]] = []
    for key in ("dependencies", "dev-dependencies", "build-dependencies"):
        table = toml_data.get(key)
        if isinstance(table, dict):
            for dep_name, spec in table.items():
                found.append((key, dep_name, spec))
    target_table = toml_data.get("target")
    if isinstance(target_table, dict):
        for target_cfg, subtables in target_table.items():
            if isinstance(subtables, dict):
                for key in ("dependencies", "dev-dependencies", "build-dependencies"):
                    table = subtables.get(key)
                    if isinstance(table, dict):
                        for dep_name, spec in table.items():
                            found.append((f"target.{target_cfg}.{key}", dep_name, spec))
    return found
