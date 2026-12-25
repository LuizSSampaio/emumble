"""Shared fixture builders and unittest base classes for E2E self-checks."""

from __future__ import annotations

import sys
from pathlib import Path

_CHECKS_DIR = Path(__file__).resolve().parent.parent
_E2E_DIR = _CHECKS_DIR.parent
if str(_E2E_DIR) not in sys.path:
    sys.path.insert(0, str(_E2E_DIR))

from .compliant_repo import _write_compliant_repo  # noqa: E402
from .suite_base import CHECKS_DIR, E2E_DIR, FixtureTestCase, RegressionTestCase  # noqa: E402
from .templates import (  # noqa: E402
    COMPLIANT_APP_MAIN_RS,
    COMPLIANT_CARGO_CONFIG,
    COMPLIANT_CI_YML,
    COMPLIANT_DEVENV_LOCK,
    COMPLIANT_DEVENV_NIX,
    COMPLIANT_DEVENV_YAML,
)
from .vendor import (  # noqa: E402
    _build_vendor_and_cargo_home,
    _generate_lockfile_with_pinned_rune,
    _sha256_file,
    _write_vendored_crate,
)

__all__ = [
    "CHECKS_DIR",
    "COMPLIANT_APP_MAIN_RS",
    "COMPLIANT_CARGO_CONFIG",
    "COMPLIANT_CI_YML",
    "COMPLIANT_DEVENV_LOCK",
    "COMPLIANT_DEVENV_NIX",
    "COMPLIANT_DEVENV_YAML",
    "E2E_DIR",
    "FixtureTestCase",
    "RegressionTestCase",
    "_build_vendor_and_cargo_home",
    "_generate_lockfile_with_pinned_rune",
    "_sha256_file",
    "_write_compliant_repo",
    "_write_vendored_crate",
]
