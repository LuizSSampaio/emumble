"""YAML file loading and GitHub Actions CI job/matrix/env expansion helpers."""

from __future__ import annotations

import itertools
import re
from pathlib import Path
from typing import Any

from .models import CheckContext
from .yaml_lex import YamlParseError
from .yaml_parser import parse_yaml_subset


def load_yaml_file(
    ctx: CheckContext,
    path: Path,
    run_ruby_check: bool = True,
) -> tuple[Any | None, str | None]:
    if not path.is_file():
        return None, f"Missing YAML file: {path}"
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as exc:
        return None, f"Failed to read {path}: {exc}"

    try:
        doc = parse_yaml_subset(text)
    except YamlParseError as exc:
        return None, f"YAML parse error in {path}: {exc}"

    if run_ruby_check:
        ruby = ctx.which("ruby")
        if ruby:
            res = ctx.run(
                [
                    ruby,
                    "-ryaml",
                    "-e",
                    "YAML.safe_load(File.read(ARGV[0]), permitted_classes: [], aliases: true)",
                    str(path),
                ],
                timeout=30.0,
            )
            if res.returncode != 0:
                return None, f"ruby YAML.safe_load rejected {path}: {res.combined}"

    return doc, None


def get_yaml_on_section(doc: dict[Any, Any]) -> Any:
    """Resolve GitHub Actions `on:` trigger accounting for YAML 1.1 `True` key."""
    if "on" in doc:
        return doc["on"]
    if True in doc:
        return doc[True]
    return None


def _subst_matrix(value: Any, matrix_vars: dict[str, Any]) -> Any:
    if isinstance(value, str):
        out = value
        for mk, mv in matrix_vars.items():
            out = re.sub(
                r"\$\{\{\s*matrix\." + re.escape(mk) + r"\s*\}\}",
                str(mv),
                out,
            )
        return out
    if isinstance(value, list):
        return [_subst_matrix(v, matrix_vars) for v in value]
    if isinstance(value, dict):
        return {k: _subst_matrix(v, matrix_vars) for k, v in value.items()}
    return value


def expand_ci_jobs(doc: dict[Any, Any]) -> list[dict[str, Any]]:
    """Expand `jobs` (including `strategy.matrix`) into concrete job definitions."""
    jobs = doc.get("jobs")
    if not isinstance(jobs, dict):
        return []

    expanded: list[dict[str, Any]] = []
    for job_name, job_cfg in jobs.items():
        if not isinstance(job_cfg, dict):
            continue
        strategy = job_cfg.get("strategy")
        matrix = strategy.get("matrix") if isinstance(strategy, dict) else None

        matrix_combos: list[dict[str, Any]] = []
        if isinstance(matrix, dict):
            axes: dict[str, list[Any]] = {}
            for k, v in matrix.items():
                if k in ("include", "exclude"):
                    continue
                if isinstance(v, list) and v:
                    axes[str(k)] = v
            if axes:
                keys = list(axes.keys())
                for prod in itertools.product(*(axes[k] for k in keys)):
                    matrix_combos.append(dict(zip(keys, prod)))
            excludes = matrix.get("exclude")
            if isinstance(excludes, list):
                filtered: list[dict[str, Any]] = []
                for combo in matrix_combos:
                    excluded = any(
                        isinstance(ex, dict) and all(combo.get(ek) == ev for ek, ev in ex.items())
                        for ex in excludes
                    )
                    if not excluded:
                        filtered.append(combo)
                matrix_combos = filtered
            includes = matrix.get("include")
            if isinstance(includes, list):
                if not matrix_combos:
                    for inc in includes:
                        if isinstance(inc, dict):
                            matrix_combos.append(dict(inc))
                else:
                    for inc in includes:
                        if isinstance(inc, dict):
                            # Attach matching extra keys or add new combo
                            matched = False
                            for combo in matrix_combos:
                                if all(combo.get(ik) == iv for ik, iv in inc.items() if ik in combo):
                                    combo.update(inc)
                                    matched = True
                            if not matched:
                                matrix_combos.append(dict(inc))

        if not matrix_combos:
            matrix_combos = [{}]

        for combo in matrix_combos:
            concrete = _subst_matrix(job_cfg, combo)
            concrete["_job_name"] = str(job_name)
            concrete["_matrix"] = combo
            expanded.append(concrete)
    return expanded


def collect_job_env(doc: dict[Any, Any], job: dict[str, Any], step: dict[str, Any] | None = None) -> dict[str, str]:
    merged: dict[str, str] = {}
    for container in (doc, job, step):
        if isinstance(container, dict) and isinstance(container.get("env"), dict):
            for k, v in container["env"].items():
                merged[str(k)] = "" if v is None else str(v)
    return merged
