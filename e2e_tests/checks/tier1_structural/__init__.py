"""Tier 1 structural, toolchain, and CI checks (23 checks)."""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Callable

_E2E_DIR = Path(__file__).resolve().parent.parent.parent
if str(_E2E_DIR) not in sys.path:
    sys.path.insert(0, str(_E2E_DIR))

from checks.common import CheckContext, CheckResult  # noqa: E402
from .ci_checks import (  # noqa: E402
    check_t1_f8_01,
    check_t1_f8_02,
    check_t1_f8_03,
    check_t1_f8_04,
    check_t1_f8_05,
)
from .domains import (
    check_t1_f3_01,
    check_t1_f3_02,
    check_t1_f3_03,
    check_t1_f3_05,
)
from .linux_toolchain import (
    _load_devenv_summary,
    _pkg_matches,
    check_t1_f6_01,
    check_t1_f6_02,
    check_t1_f6_03,
    check_t1_f6_04,
    check_t1_f6_05,
)
from .windows_toolchain import (
    check_t1_f7_01,
    check_t1_f7_02,
    check_t1_f7_03,
    check_t1_f7_04,
)
from .workspace import (
    check_t1_f1_01,
    check_t1_f1_02,
    check_t1_f1_03,
    check_t1_f1_04,
    check_t1_f1_05,
)

CHECKS: list[tuple[str, Callable[[CheckContext], CheckResult]]] = [
    ("T1-F1-01", check_t1_f1_01),
    ("T1-F1-02", check_t1_f1_02),
    ("T1-F1-03", check_t1_f1_03),
    ("T1-F1-04", check_t1_f1_04),
    ("T1-F1-05", check_t1_f1_05),
    ("T1-F3-01", check_t1_f3_01),
    ("T1-F3-02", check_t1_f3_02),
    ("T1-F3-03", check_t1_f3_03),
    ("T1-F3-05", check_t1_f3_05),
    ("T1-F6-01", check_t1_f6_01),
    ("T1-F6-02", check_t1_f6_02),
    ("T1-F6-03", check_t1_f6_03),
    ("T1-F6-04", check_t1_f6_04),
    ("T1-F6-05", check_t1_f6_05),
    ("T1-F7-01", check_t1_f7_01),
    ("T1-F7-02", check_t1_f7_02),
    ("T1-F7-03", check_t1_f7_03),
    ("T1-F7-04", check_t1_f7_04),
    ("T1-F8-01", check_t1_f8_01),
    ("T1-F8-02", check_t1_f8_02),
    ("T1-F8-03", check_t1_f8_03),
    ("T1-F8-04", check_t1_f8_04),
    ("T1-F8-05", check_t1_f8_05),
]


def run_all(ctx: CheckContext) -> list[CheckResult]:
    return [fn(ctx) for _, fn in CHECKS]


__all__ = [
    "CHECKS",
    "_load_devenv_summary",
    "_pkg_matches",
    "check_t1_f1_01",
    "check_t1_f1_02",
    "check_t1_f1_03",
    "check_t1_f1_04",
    "check_t1_f1_05",
    "check_t1_f3_01",
    "check_t1_f3_02",
    "check_t1_f3_03",
    "check_t1_f3_05",
    "check_t1_f6_01",
    "check_t1_f6_02",
    "check_t1_f6_03",
    "check_t1_f6_04",
    "check_t1_f6_05",
    "check_t1_f7_01",
    "check_t1_f7_02",
    "check_t1_f7_03",
    "check_t1_f7_04",
    "check_t1_f8_01",
    "check_t1_f8_02",
    "check_t1_f8_03",
    "check_t1_f8_04",
    "check_t1_f8_05",
    "run_all",
]
