"""Tier 2 boundary, negative, and invariant checks (22 checks)."""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Callable

_E2E_DIR = Path(__file__).resolve().parent.parent.parent
if str(_E2E_DIR) not in sys.path:
    sys.path.insert(0, str(_E2E_DIR))

from checks.common import CheckContext, CheckResult  # noqa: E402
from .ci_core import check_t2_f8_01, check_t2_f8_02, check_t2_f8_03  # noqa: E402
from .ci_policy import check_t2_f8_04, check_t2_f8_05
from .domains import check_t2_f3_01, check_t2_f3_02, check_t2_f3_04
from .env_safety import check_t2_f1_03
from .linux_toolchain import (
    check_t2_f6_01,
    check_t2_f6_02,
    check_t2_f6_03,
    check_t2_f6_04,
    check_t2_f6_05,
)
from .windows_toolchain import (
    check_t2_f7_01,
    check_t2_f7_02,
    check_t2_f7_04,
    check_t2_f7_05,
)
from .workspace import (
    check_t2_f1_01,
    check_t2_f1_02,
    check_t2_f1_04,
    check_t2_f1_05,
)

CHECKS: list[tuple[str, Callable[[CheckContext], CheckResult]]] = [
    ("T2-F1-01", check_t2_f1_01),
    ("T2-F1-02", check_t2_f1_02),
    ("T2-F1-03", check_t2_f1_03),
    ("T2-F1-04", check_t2_f1_04),
    ("T2-F1-05", check_t2_f1_05),
    ("T2-F3-01", check_t2_f3_01),
    ("T2-F3-02", check_t2_f3_02),
    ("T2-F3-04", check_t2_f3_04),
    ("T2-F6-01", check_t2_f6_01),
    ("T2-F6-02", check_t2_f6_02),
    ("T2-F6-03", check_t2_f6_03),
    ("T2-F6-04", check_t2_f6_04),
    ("T2-F6-05", check_t2_f6_05),
    ("T2-F7-01", check_t2_f7_01),
    ("T2-F7-02", check_t2_f7_02),
    ("T2-F7-04", check_t2_f7_04),
    ("T2-F7-05", check_t2_f7_05),
    ("T2-F8-01", check_t2_f8_01),
    ("T2-F8-02", check_t2_f8_02),
    ("T2-F8-03", check_t2_f8_03),
    ("T2-F8-04", check_t2_f8_04),
    ("T2-F8-05", check_t2_f8_05),
]


def run_all(ctx: CheckContext) -> list[CheckResult]:
    return [fn(ctx) for _, fn in CHECKS]


__all__ = [
    "CHECKS",
    "check_t2_f1_01",
    "check_t2_f1_02",
    "check_t2_f1_03",
    "check_t2_f1_04",
    "check_t2_f1_05",
    "check_t2_f3_01",
    "check_t2_f3_02",
    "check_t2_f3_04",
    "check_t2_f6_01",
    "check_t2_f6_02",
    "check_t2_f6_03",
    "check_t2_f6_04",
    "check_t2_f6_05",
    "check_t2_f7_01",
    "check_t2_f7_02",
    "check_t2_f7_04",
    "check_t2_f7_05",
    "check_t2_f8_01",
    "check_t2_f8_02",
    "check_t2_f8_03",
    "check_t2_f8_04",
    "check_t2_f8_05",
    "run_all",
]
